//! The fixture of the MCP server tests (spec 021): a real vault, the server on a socket in a
//! temporary directory, a fake window that answers action calls and records them, the registration
//! dialogs and call prompts caught on channels, and agents that are real rmcp clients talking through the real
//! `--mcp-agent` helper. Included per binary via `#[path = "common/mcp_fixture.rs"] mod mcp_fixture;`.
#![allow(dead_code, clippy::disallowed_methods)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use haex_crdt::{Database, DatabaseConfig, SqlCipherKey, TestSigner};
use rmcp::ServiceExt;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use haex_lib::chat::tools::action_bridge::{ActionBridge, ActionReply};
use haex_lib::chat::tools::action_catalog::{ActionCatalog, ExtensionToolCatalog};
use haex_lib::chat::tools::action_tool::AgentActionDef;
use haex_lib::chat::tools::native_action::NativeExecutors;
use haex_lib::chat::tools::Tool as ChatTool;
use haex_lib::identity::{
    haex_migration_source, installation_id_path, read_or_mint_installation_uuid, HaexBootstrap,
    HAEX_TRIGGER_VERSION,
};
use haex_lib::mcp_server::agent_log::{self, AgentLogEntry};
use haex_lib::mcp_server::connection::now_millis;
use haex_lib::mcp_server::delegates::DelegateHub;
use haex_lib::mcp_server::endpoint::{self, endpoint_name};
use haex_lib::mcp_server::grants::Rights;
use haex_lib::mcp_server::helper::{self, HelperArgs, HelperEnv};
use haex_lib::mcp_server::prompts::{
    new_registration_prompts, CallDecision, CallPrompts, CallQuestion, RegistrationPrompts,
    RegistrationQuestion,
};
use haex_lib::mcp_server::registry;
use haex_lib::mcp_server::server::{start, Limits, Notice, Running, StartArgs};
use haex_lib::prompt_park::PromptPark;
use haex_lib::storage::known_devices;
use haex_lib::storage::preferences::{self, PrefScope};
use haex_lib::vault_events::{changes_channel, VaultChanges};
use haex_lib::vault_gate::{VaultDb, VaultGate};

#[path = "mcp_fixture_agent_client.rs"]
mod agent_client;
#[path = "mcp_fixture_profiles.rs"]
mod profiles;

// Every test crate that includes the fixture uses a part of it.
#[allow(unused_imports)]
pub use agent_client::{
    call, call_with, error_code, next_list_change, tool_names, wait_for_tools, Agent, AgentClient,
};

pub const WAIT: Duration = Duration::from_secs(5);

/// The actions the fake window offers: read and write in two scopes, one action only external
/// agents may call, and a guardrail that must never reach anyone.
pub fn test_catalog() -> Vec<AgentActionDef> {
    [
        ("wm.state.get", "wm.read", "read", true),
        ("settings.get", "settings.read", "read", true),
        (
            "settings.appearance.setColorScheme",
            "settings.device",
            "write",
            true,
        ),
        ("chat.thread.delete", "chat.write", "destructive", true),
        ("chat.message.send", "chat.write", "write", false),
        ("settings.agents.mcp.enable", "guardrails", "write", false),
    ]
    .into_iter()
    .map(|(id, scope, effect, builtin)| {
        serde_json::from_value(json!({
            "toolName": id.replace('.', "_"),
            "actionId": id,
            "description": format!("The action {id}."),
            "inputSchema": { "type": "object", "properties": { "x": { "type": "string" } } },
            "effect": effect,
            "scope": scope,
            "builtinAgentCallable": builtin,
        }))
        .expect("definition")
    })
    .collect()
}

pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub db: VaultDb,
    pub device: Uuid,
    pub env: HelperEnv,
    pub prompts: RegistrationPrompts,
    pub asked: mpsc::UnboundedReceiver<(String, RegistrationQuestion)>,
    pub calls: CallPrompts,
    pub call_asked: mpsc::UnboundedReceiver<(String, CallQuestion)>,
    pub limits: Limits,
    pub catalog: ActionCatalog,
    /// The extension tools a test publishes (spec 021 US4).
    pub extension_tools: ExtensionToolCatalog,
    /// Where a test announces changed tables, as the vault observer does in the app.
    pub vault_changes: VaultChanges,
    pub bridge: ActionBridge,
    /// Native executors a test adds (ADR 0011).
    pub native: NativeExecutors,
    /// The command tool a test sets; `None` is a device that runs no commands (US5).
    pub command_tool: Option<Arc<dyn ChatTool>>,
    /// The passes of delegates' starts (spec 021 US6).
    pub delegates: Arc<DelegateHub>,
    /// `Some(0)` starts the HTTP way on a free port (spec 021 PR G).
    pub http_port: Option<u16>,
    /// `false` is a phone: no socket for the helper (research R12).
    pub program_way: bool,
    /// The device's external access (spec 102 FR-011); `false` admits delegates' passes only.
    pub external: bool,
    /// The profiles a test made, by the rights they give: agents with the same rights share one.
    pub profiles: Mutex<Vec<(Rights, Uuid)>>,
    /// `(actionId, caller)` of every action the fake window ran.
    pub window_calls: Arc<Mutex<Vec<(String, Value)>>>,
    pub notices: Arc<Mutex<Vec<Notice>>>,
    pub session: CancellationToken,
}

pub fn fixture() -> Fixture {
    fixture_with(Duration::from_secs(300))
}

/// A fixture whose call prompts end after `call_timeout`.
pub fn fixture_with(call_timeout: Duration) -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = Database::open(DatabaseConfig {
        path: dir.path().join("vault.db"),
        key: SqlCipherKey::new("mcp-server"),
        create_if_missing: true,
        bootstrap: Arc::new(HaexBootstrap::new(installation_id_path(dir.path()))),
        signature_provider: Arc::new(TestSigner::new(&uuid::Uuid::new_v4().to_string())),
        migration_source: haex_migration_source(),
        trigger_version: HAEX_TRIGGER_VERSION,
        max_transaction_bytes: haex_crdt::MAX_CRDT_TRANSACTION_BYTES,
        max_value_bytes: haex_crdt::MAX_VALUE_BYTES,
        hold_limits: haex_crdt::HoldLimits::default(),
        hold_policy: std::sync::Arc::new(haex_crdt::NoHoldPolicy),
    })
    .expect("open the vault");
    // MCP tests exercise an agent's approval mode; the chat-wide gate is explicitly Auto so it
    // does not add a second, unrelated prompt to every action.
    database
        .write(|tx| {
            preferences::insert_or_update(tx, PrefScope::Vault, "chat.permission_mode", "auto")?;
            Ok(())
        })
        .expect("set the chat permission mode");
    let installation =
        read_or_mint_installation_uuid(&installation_id_path(dir.path())).expect("installation");
    let device = haex_lib::storage::query::read(&database, |q| {
        known_devices::get_vault_device_uuid(q, installation)
    })
    .expect("read")
    .expect("this device is registered");
    let db = VaultGate::new()
        .vault_db(Arc::new(database))
        .expect("open the gate");
    let prompts = new_registration_prompts();
    let (tell, asked) = mpsc::unbounded_channel();
    prompts.set_emitter(Arc::new(
        move |id: &str, question: &RegistrationQuestion| {
            tell.send((id.to_owned(), question.clone())).is_ok()
        },
    ));
    let calls: CallPrompts = PromptPark::new(call_timeout);
    let (tell, call_asked) = mpsc::unbounded_channel();
    calls.set_emitter(Arc::new(move |id: &str, question: &CallQuestion| {
        tell.send((id.to_owned(), question.clone())).is_ok()
    }));
    let catalog = ActionCatalog::default();
    catalog.replace(test_catalog());
    let bridge = ActionBridge::default();
    let window_calls = Arc::new(Mutex::new(Vec::new()));
    let answering = bridge.clone();
    let seen = Arc::clone(&window_calls);
    bridge.set_emitter(Arc::new(move |_event: &str, payload: Value| {
        let action = payload["actionId"].as_str().unwrap_or_default().to_owned();
        seen.lock()
            .expect("calls")
            .push((action.clone(), payload["caller"].clone()));
        let id =
            Uuid::parse_str(payload["requestId"].as_str().unwrap_or_default()).expect("request id");
        answering.resolve(
            id,
            ActionReply::Ok {
                result: json!({ "ran": action }),
            },
        );
    }));
    let env = HelperEnv {
        socket_dir: dir.path().join("sockets"),
        credential_dir: dir.path().join("config").join("mcp-agents"),
    };
    Fixture {
        dir,
        db,
        device,
        env,
        prompts,
        asked,
        calls,
        call_asked,
        limits: Limits::default(),
        catalog,
        extension_tools: ExtensionToolCatalog::default(),
        vault_changes: changes_channel(),
        bridge,
        native: NativeExecutors::default(),
        command_tool: None,
        delegates: Arc::default(),
        http_port: None,
        program_way: true,
        external: true,
        profiles: Mutex::new(Vec::new()),
        window_calls,
        notices: Arc::new(Mutex::new(Vec::new())),
        session: CancellationToken::new(),
    }
}

impl Fixture {
    pub async fn server(&self) -> Running {
        let notices = Arc::clone(&self.notices);
        start(StartArgs {
            db: self.db.clone(),
            device: self.device,
            socket_dir: self.env.socket_dir.clone(),
            parent: self.session.clone(),
            catalog: self.catalog.clone(),
            extension_tools: self.extension_tools.clone(),
            vault_changes: self.vault_changes.clone(),
            bridge: self.bridge.clone(),
            native: self.native.clone(),
            command_tool: self.command_tool.clone(),
            prompts: self.prompts.clone(),
            calls: self.calls.clone(),
            delegates: Arc::clone(&self.delegates),
            notify: Arc::new(move |notice| notices.lock().expect("notices").push(notice)),
            limits: self.limits,
            http_port: self.http_port,
            program_way: self.program_way,
            external: self.external,
        })
        .await
        .expect("the server starts")
    }

    /// An agent started with `slug`, as an rmcp client behind the real helper. The helper's exit
    /// code arrives through the handle.
    pub async fn agent(&self, slug: &str) -> Result<(Agent, JoinHandle<i32>), JoinHandle<i32>> {
        self.helper(HelperArgs {
            slug: slug.to_owned(),
            vault: None,
            delegate_token: None,
            endpoint_dir: None,
        })
        .await
    }

    /// A delegate haex-vault started with `args` (spec 021 US6), behind the real helper.
    pub async fn delegate(
        &self,
        args: &[String],
    ) -> Result<(Agent, JoinHandle<i32>), JoinHandle<i32>> {
        let args = helper::parse_args(args[1..].iter().cloned()).expect("the helper's arguments");
        self.helper(args).await
    }

    async fn helper(&self, args: HelperArgs) -> Result<(Agent, JoinHandle<i32>), JoinHandle<i32>> {
        let (agent_in, helper_stdin) = tokio::io::duplex(64 * 1024);
        let (helper_stdout, agent_out) = tokio::io::duplex(64 * 1024);
        let env = self.env.clone();
        let helper =
            tokio::spawn(async move { helper::run(args, env, helper_stdin, helper_stdout).await });
        match tokio::time::timeout(WAIT, AgentClient::default().serve((agent_out, agent_in))).await
        {
            Ok(Ok(client)) => Ok((client, helper)),
            _ => Err(helper),
        }
    }

    pub async fn next_question(&mut self) -> (String, RegistrationQuestion) {
        tokio::time::timeout(WAIT, self.asked.recv())
            .await
            .expect("a registration dialog in time")
            .expect("the dialog channel is open")
    }

    pub async fn no_question(&mut self) {
        assert!(
            tokio::time::timeout(Duration::from_millis(300), self.asked.recv())
                .await
                .is_err(),
            "no registration dialog"
        );
    }

    pub async fn next_call(&mut self) -> (String, CallQuestion) {
        tokio::time::timeout(WAIT, self.call_asked.recv())
            .await
            .expect("a call prompt in time")
            .expect("the prompt channel is open")
    }

    pub async fn no_call_prompt(&mut self) {
        assert!(
            tokio::time::timeout(Duration::from_millis(300), self.call_asked.recv())
                .await
                .is_err(),
            "no call prompt"
        );
    }

    pub fn answer_call(&self, id: &str, decision: CallDecision) {
        assert!(self.calls.answer(id, decision), "the prompt waits");
    }

    /// The id of the agent registered as `slug`.
    pub async fn agent_id(&self, slug: &str) -> Uuid {
        let device = self.device;
        let slug = slug.to_owned();
        self.db
            .read(move |q| registry::list(q, device))
            .await
            .expect("the agents")
            .into_iter()
            .find(|agent| agent.slug == slug)
            .expect("registered")
            .id
    }

    /// The log of the agent registered as `slug`, newest first.
    pub async fn log_of(&self, slug: &str) -> Vec<AgentLogEntry> {
        let device = self.device;
        let slug = slug.to_owned();
        self.db
            .write(move |tx| {
                let agent = registry::list(tx, device)?
                    .into_iter()
                    .find(|agent| agent.slug == slug)
                    .expect("registered");
                agent_log::read(tx, device, agent.id, None, None, 200, now_millis())
            })
            .await
            .expect("the log")
    }

    pub fn credential_file(&self, slug: &str) -> std::path::PathBuf {
        helper::credential_path(&self.env, &endpoint_name(self.device), slug)
    }

    pub fn window_calls(&self) -> Vec<(String, Value)> {
        self.window_calls.lock().expect("calls").clone()
    }

    /// A raw connection that only greets, for the limits.
    pub async fn greet_raw(&self, slug: &str, token: Option<&str>) -> (Value, endpoint::BoxStream) {
        let name = endpoint_name(self.device);
        let mut stream = endpoint::connect(&self.env.socket_dir, &name)
            .await
            .expect("connect");
        let greeting = json!({ "hello": 1, "slug": slug, "token": token, "delegate": false });
        stream
            .write_all(format!("{greeting}\n").as_bytes())
            .await
            .expect("greet");
        let mut reader = BufReader::new(&mut stream);
        let mut line = String::new();
        tokio::time::timeout(WAIT, reader.read_line(&mut line))
            .await
            .expect("a reply in time")
            .expect("read");
        let reply = serde_json::from_str(line.trim_end()).expect("json reply");
        (reply, stream)
    }
}
