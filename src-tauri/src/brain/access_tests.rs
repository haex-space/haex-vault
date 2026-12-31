//! What an agent over haex-vault's MCP server gets of the knowledge base (haex-brain T132, its
//! `contracts/knowledge-access.md`): the read and propose actions of its profile, as itself.

use std::sync::Arc;

use brain_core::actor::Actor;
use brain_core::settings::Settings;
use futures::future::BoxFuture;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::ports::Ports;
use super::tools::{
    ops, BrainActions, BrainEnv, OpenVault, PortsKey, ADD_PAGE, AGENT_ACTION_IDS, BRAIN_ACTION_IDS,
    KNOWLEDGE_SCOPES, PROPOSALS, PROPOSE, PROPOSE_ACTION_IDS, READ_ACTION_IDS, SEARCH,
    USER_ACTION_IDS,
};
use crate::agent_profiles::{store, Subject, STANDARD_PROFILE_ID};
use crate::caller::Caller;
use crate::chat::tools::native_action::{NativeCall, NativeError, NativeExecutor, NativeExecutors};
use crate::chat::tools::permission::PermissionMode;
use crate::error::HaexError;
use crate::identity::{installation_id_path, read_or_mint_installation_uuid};
use crate::instances::vault_paths::VaultPaths;
use crate::mcp_server::grants::{default_rights, OperateLevel};
use crate::mcp_server::registry::{register, AgentKind, NewAgent, Transport};
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::{VaultDb, VaultGate};

const QUOTE: &str = "Das Pendel hat die Masse m = 0,50 kg.";

struct TempVault {
    db: VaultDb,
    device: Uuid,
    dir: Arc<tempfile::TempDir>,
    source: String,
}

impl BrainEnv for TempVault {
    fn database(&self) -> Result<VaultDb, HaexError> {
        Ok(self.db.clone())
    }

    fn open_vault<'a>(&'a self, _db: &'a VaultDb) -> BoxFuture<'a, Result<OpenVault, HaexError>> {
        let open = OpenVault {
            key: PortsKey {
                vault: "v".into(),
                device: self.device,
                settings: Settings {
                    permitted_sources: vec![self.source.clone()],
                    ..Settings::default()
                },
            },
            paths: VaultPaths::new(self.dir.path()),
        };
        Box::pin(async { Ok(open) })
    }
}

/// An open vault with the page "Pendel" of the expert "Physik" and a permitted source file.
fn vault() -> TempVault {
    let (dir, database) = open_test_vault();
    let installation =
        read_or_mint_installation_uuid(&installation_id_path(dir.path())).expect("installation");
    let device = crate::storage::query::read(&database, |q| {
        known_devices::get_vault_device_uuid(q, installation)
    })
    .expect("read")
    .expect("this device");
    let db = VaultGate::new()
        .vault_db(Arc::new(database))
        .expect("a vault handle");
    let file = dir.path().join("messung.txt");
    std::fs::write(&file, QUOTE).expect("a source");
    TempVault {
        db,
        device,
        source: file.to_string_lossy().into_owned(),
        dir: Arc::new(dir),
    }
}

/// An agent outside haex-vault whose profile is "Standard" plus `scopes` of the knowledge base.
async fn agent(vault: &TempVault, scopes: &[&str]) -> Uuid {
    let device = vault.device;
    let mut rights = default_rights();
    for scope in scopes {
        rights
            .operate
            .insert((*scope).to_owned(), OperateLevel::Write);
    }
    let name = format!("agent-{}", Uuid::new_v4().simple());
    vault
        .db
        .write(move |tx| {
            let new = NewAgent {
                kind: AgentKind::External,
                slug: name.clone(),
                client_name: name.clone(),
                client_version: None,
                transport: Transport::Ipc,
            };
            let agent = register(tx, device, &new, &name, STANDARD_PROFILE_ID, 1)?;
            let profile = Uuid::new_v4();
            store::create_profile(tx, profile, &name)?;
            store::set_rights(tx, profile, &rights)?;
            store::set_membership(tx, &Subject::Agent(agent.id), profile)?;
            Ok(agent.id)
        })
        .await
        .expect("registered")
}

async fn call(
    actions: &BrainActions<TempVault>,
    agent: Uuid,
    action: &str,
    input: Value,
) -> Result<Value, NativeError> {
    let call = NativeCall {
        caller: Caller::ExternalAgent {
            id: agent.to_string(),
        },
        mode: PermissionMode::Auto,
    };
    actions
        .run(action, input, &call, &CancellationToken::new())
        .await
        .map(|reply| reply.result)
}

#[test]
fn an_agent_is_offered_the_read_and_propose_actions_only() {
    let mut expected = [READ_ACTION_IDS, PROPOSE_ACTION_IDS].concat();
    expected.sort_unstable();
    let mut listed = AGENT_ACTION_IDS.to_vec();
    listed.sort_unstable();
    assert_eq!(listed, expected);

    let executors = NativeExecutors::default();
    executors.add(Arc::new(BrainActions::new(vault())));
    let external = executors.external_ids();
    for id in BRAIN_ACTION_IDS {
        assert_eq!(external.contains(id), !USER_ACTION_IDS.contains(id), "{id}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_reads_and_proposes_what_its_profile_gives_as_itself() {
    let vault = vault();
    let source = vault.source.clone();
    let add = json!({ "expert": "Physik", "title": "Pendel" });
    let op = ops::parse_op(ADD_PAGE, add.clone())
        .expect("an action")
        .expect("valid input");
    let (paths, device) = (VaultPaths::new(vault.dir.path()), vault.device);
    let none = agent(&vault, &[]).await;
    let reader = agent(&vault, &KNOWLEDGE_SCOPES[..1]).await;
    let writer = agent(&vault, &KNOWLEDGE_SCOPES).await;
    let other = agent(&vault, &KNOWLEDGE_SCOPES).await;
    let db = vault.db.clone();
    tokio::task::spawn_blocking(move || {
        let ports = Ports::new(&paths, "v", Settings::default(), device).expect("ports");
        ops::run(&db, &ports.env(), &Actor::User, None, true, op).expect("the page");
    })
    .await
    .expect("the user adds the page");

    let actions = BrainActions::new(vault);
    let terms = json!({ "terms": "Pendel" });
    let proposal = json!({
        "expert": "Physik",
        "page": "Pendel",
        "type": "measured_value",
        "frame_independent": true,
        "quotes": [{ "source": source, "text": QUOTE, "language": "de" }],
        "structured": {
            "subject": { "kind": "surface", "value": "Pendel" },
            "property": { "kind": "term", "value": "mass" },
            "value": { "kind": "measure", "value": { "value": 0.5, "unit": "kg" } },
        },
    });

    let error = call(&actions, none, SEARCH, terms.clone()).await;
    assert_eq!(error.expect_err("no grant").code, "not_allowed");
    call(&actions, reader, SEARCH, terms)
        .await
        .expect("a reader searches");
    let error = call(&actions, reader, PROPOSE, proposal.clone()).await;
    assert_eq!(error.expect_err("read only").code, "not_allowed");
    let error = call(&actions, writer, ADD_PAGE, add).await;
    assert_eq!(error.expect_err("the user's").code, "forbidden_for_agents");

    let result = call(&actions, writer, PROPOSE, proposal)
        .await
        .expect("a proposal");
    assert_eq!(result["checks"]["quote"], "passed", "{result}");
    let mine = call(&actions, writer, PROPOSALS, json!({})).await;
    let theirs = call(&actions, other, PROPOSALS, json!({})).await;
    let count = |list: Result<Value, NativeError>| {
        list.expect("a list")["proposals"]
            .as_array()
            .expect("proposals")
            .len()
    };
    assert_eq!(count(mine), 1, "its own proposal");
    assert_eq!(count(theirs), 0, "no one else's");

    // The ports hold a blocking client, which may not be dropped on the runtime.
    tokio::task::spawn_blocking(move || drop(actions))
        .await
        .expect("dropped");
}
