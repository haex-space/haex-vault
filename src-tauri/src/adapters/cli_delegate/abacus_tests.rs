//! The Abacus delegate adapter against a shell stub that speaks the JSON-lines protocol of
//! `data-model.md` §4 (spec 096, T016). No real Abacus account is used: the stub stands in for the
//! program, the credential is a placeholder entry of a test vault.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tempfile::TempDir;

use super::{
    approval_answer, build_command, chosen_model, fatal_reason, parse_line,
    spawn_abacus_invocation_with_coverage, startup_error, user_line, write_attachments, Line,
    APPROVAL_SETTINGS_FILE, CREDENTIAL_REFUSED, NOT_CONNECTED,
};
use crate::adapters::cli_delegate::autonomy::AutonomyMode;
use crate::adapters::cli_delegate::{CliDelegateAdapter, DelegateChatContext, DelegateVendor};
use crate::adapters::types::{
    Attachment, AttachmentKind, ChatMessage, ChatRequest, ChatRole, StreamChunk, StreamError,
};
use crate::adapters::{AdapterError, ProviderAdapter};
use crate::chat::tools::ApprovalDecision;
use crate::cli_tools::installed::CONFIRMED_FILE;
use crate::cli_tools::runtime::{DelegateRuntime, RunFolder};
use crate::instances::vault_paths::VaultPaths;
use crate::passwords::test_support::open_test_vault;
use crate::providers::delegate_credential::{self, KIND_DEVICE_CODE};
use crate::storage::preferences::{self, PrefScope};
use crate::vault_gate::{VaultDb, VaultGate};

#[path = "abacus_approvals_tests.rs"]
mod approvals;
#[path = "abacus_failures_tests.rs"]
mod failures;
#[path = "abacus_launch_tests.rs"]
mod launch;
#[path = "abacus_own_web_tests.rs"]
mod own_web;
#[path = "abacus_secrets_tests.rs"]
mod secrets;
#[path = "abacus_shutdown_tests.rs"]
mod shutdown;
#[path = "abacus_stream_tests.rs"]
mod stream;
#[path = "abacus_ungated_tests.rs"]
mod ungated;
#[path = "abacus_wire_messages_tests.rs"]
mod wire_messages;

const CODE: &str = "placeholder-device-code-of-abacus-tests";

/// A `can_use_tool` request for a tool of an MCP server, in the shape version 2.10.23 builds it
/// (`tool.endpoint` `mcp_call`, `tool.args.server_id` and `tool_name`).
fn mcp_request(server: &str, endpoint: &str) -> String {
    json!({
        "type": "control_request",
        "request_id": "perm-5",
        "request": {
            "subtype": "can_use_tool",
            "tool_call_id": "t5",
            "request": {
                "type": "generic",
                "tool": {
                    "id": "t5",
                    "name": "mcp_call",
                    "args": { "server_id": server, "tool_name": "browser_click", "arguments": { "ref": 3 } },
                    "status": "executing",
                    "endpoint": endpoint
                },
                "displayName": "browser_click",
                "toolName": format!("mcp__{server}__browser_click")
            }
        }
    })
    .to_string()
}

// ---- the program as a stub ----

const ACCOUNT: uuid::Uuid = uuid::Uuid::from_u128(1);

struct Fixture {
    dir: TempDir,
    db: VaultDb,
    _vault_dir: TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let (vault_dir, database) = open_test_vault();
        let db = VaultGate::new().vault_db(Arc::new(database)).unwrap();
        delegate_credential::save(&db, "abacusai", KIND_DEVICE_CODE, CODE, ACCOUNT, false)
            .await
            .unwrap();
        Self {
            dir: TempDir::new().unwrap(),
            db,
            _vault_dir: vault_dir,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// A stub program with the body `body`; it writes its arguments to `args`, its environment to
    /// `env` and the first line of its input to `input` of this fixture's folder first.
    fn stub(&self, body: &str) -> PathBuf {
        let script = format!(
            "#!/bin/sh\necho \"$@\" > '{args}'\nfor arg; do last=$arg; done\ncp \"$last\" '{settings}' 2>/dev/null\nenv > '{env}'\nIFS= read -r first\nprintf '%s\\n' \"$first\" > '{input}'\n{body}\n",
            args = self.path("args").display(),
            settings = self.path("settings").display(),
            env = self.path("env").display(),
            input = self.path("input").display(),
        );
        let path = self.path("abacusai");
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn adapter(&self, program: &Path, context: DelegateChatContext) -> CliDelegateAdapter {
        CliDelegateAdapter::new(
            DelegateVendor::Abacus,
            Vec::new(),
            DelegateRuntime::for_stub("abacusai", program, self.dir.path()),
            Some(context),
        )
        .for_provider(ACCOUNT)
    }

    fn context(&self) -> DelegateChatContext {
        DelegateChatContext {
            pending_tool_approvals: Default::default(),
            emit: Arc::new(|_event: &str, _payload: Value| {}),
            database: Some(self.db.clone()),
            children: Default::default(),
            haex: None,
            deny_rules: Vec::new(),
            tools: None,
        }
    }

    /// A context whose approval question is answered at once with `decision`; the requests that
    /// reached the bridge are recorded.
    fn answering(
        &self,
        decision: ApprovalDecision,
        seen: Arc<Mutex<Vec<Value>>>,
    ) -> DelegateChatContext {
        let context = self.context();
        let pending = context.pending_tool_approvals.clone();
        DelegateChatContext {
            emit: Arc::new(move |event: &str, payload: Value| {
                if event != "tool-permission-request" {
                    return;
                }
                let id = payload["requestId"].as_str().unwrap().parse().unwrap();
                seen.lock().unwrap().push(payload);
                let sender = pending
                    .lock()
                    .unwrap()
                    .remove(&id)
                    .expect("a pending request");
                let _ = sender.send(decision);
            }),
            ..context
        }
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap_or_default()
    }

    fn run_root(&self) -> PathBuf {
        VaultPaths::new(self.dir.path()).run_root("stub")
    }
}

fn request(model_id: &str) -> ChatRequest {
    ChatRequest {
        sampling: Default::default(),
        model_id: model_id.to_string(),
        thread_id: None,
        system_prompt: None,
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: "say hi".to_string(),
            attachments: Vec::new(),
        }],
        reasoning_requested: false,
        max_new_tokens: None,
        tools: Vec::new(),
        autonomy_mode: Default::default(),
        autonomy_deny: Default::default(),
        reasoning_option: Default::default(),
        capabilities: Default::default(),
    }
}

/// The text of a stream and how it ended.
async fn collect(
    mut stream: impl std::borrow::BorrowMut<crate::adapters::AdapterStream>,
) -> (String, Option<StreamChunk>, Option<StreamError>) {
    let stream = stream.borrow_mut();
    let mut text = String::new();
    while let Some(next) = stream.next().await {
        match next {
            Ok(StreamChunk::Delta { content, .. }) => text.push_str(&content),
            Ok(done @ StreamChunk::Done { .. }) => return (text, Some(done), None),
            Ok(StreamChunk::ToolCalls(_)) => panic!("a delegate never emits ToolCalls"),
            Ok(StreamChunk::AgentActivity { .. }) => {}
            Err(error) => return (text, None, Some(error)),
        }
    }
    (text, None, None)
}

/// What 2.10.23 reports in `init` when started with `--permission-mode supervise` (research §15).
const INIT: &str =
    r#"{"type":"system","subtype":"init","permission_mode":"DEFAULT","protocol_version":1}"#;
/// What 2.10.23 reports in `init` when started with `--permission-mode unsupervised`.
const INIT_UNSUPERVISED: &str =
    r#"{"type":"system","subtype":"init","permission_mode":"YOLO","protocol_version":1}"#;
const HELLO: &str = r#"{"type":"event","event":{"type":"text_delta","content":"Hel"}}
{"type":"event","event":{"type":"text_delta","content":"lo"}}"#;
const OK_RESULT: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello","token_usage":{"inputTokens":3,"outputTokens":2},"errors":[]}"#;

fn happy_body() -> String {
    format!("cat <<'EOF'\n{INIT}\n{HELLO}\n{OK_RESULT}\nEOF")
}

fn ungated(model_id: &str) -> ChatRequest {
    let mut asked = request(model_id);
    asked.autonomy_mode = AutonomyMode::Ungated;
    asked
}

fn ungated_body() -> String {
    format!("cat <<'EOF'\n{INIT_UNSUPERVISED}\n{HELLO}\n{OK_RESULT}\nEOF")
}

/// A stub that asks to run a tool, waits for the answer and writes the answer's line to `answer`.
fn approval_body(answer: &Path, tool: &str) -> String {
    format!(
        "cat <<'EOF'\n{INIT}\n{{\"type\":\"control_request\",\"request_id\":\"perm-1\",\"request\":{{\"subtype\":\"can_use_tool\",\"tool_call_id\":\"t1\",\"request\":{{\"tool_name\":\"{tool}\",\"tool_input\":{{\"command\":\"ls\"}}}}}}}}\nEOF\nIFS= read -r reply\nprintf '%s\\n' \"$reply\" > '{answer}'\ncat <<'EOF'\n{OK_RESULT}\nEOF",
        answer = answer.display(),
    )
}

// ---- US3: the approval posture (spec 096, T031, T032) ----

/// A stub that asks to run `tool` with the request line `request` (the JSON of the whole
/// `control_request`), waits for the answer and writes it to `answer`.
fn asking_body(answer: &Path, request: &str) -> String {
    format!(
        "cat <<'EOF'\n{INIT}\n{request}\nEOF\nIFS= read -r reply\nprintf '%s\\n' \"$reply\" > '{answer}'\ncat <<'EOF'\n{OK_RESULT}\nEOF",
        answer = answer.display(),
    )
}

fn tool_request(tool: &str) -> String {
    format!(
        "{{\"type\":\"control_request\",\"request_id\":\"perm-1\",\"request\":{{\"subtype\":\"can_use_tool\",\"tool_call_id\":\"t1\",\"request\":{{\"tool_name\":\"{tool}\",\"tool_input\":{{\"path\":\"notes.txt\"}}}}}}}}"
    )
}

/// The words of a decision that would outlive the one call; the adapter never sends any.
const PERSISTENT_WORDS: [&str; 4] = [
    "allowAlways",
    "allowYolo",
    "allow_always_with_rules",
    "question_answers",
];

/// Sets the vault's permission mode (`chat.permission_mode`).
async fn set_permission_mode(db: &VaultDb, mode: &str) {
    let mode = mode.to_owned();
    db.write(move |tx| {
        preferences::insert_or_update(tx, PrefScope::Vault, "chat.permission_mode", &mode)?;
        Ok(())
    })
    .await
    .unwrap();
}

/// Whether the process `pid` is still alive.
fn alive(pid: &str) -> bool {
    std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

async fn wait_until_gone(pid: &str) -> bool {
    for _ in 0..100 {
        if !alive(pid) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    false
}

// ---- US4: no trace in the logs (spec 096, T037) ----

const TRACE_EMAIL: &str = "trace.person@example.invalid";
const TRACE_USER_CODE: &str = "TRACE-USER-CODE-5521";
const TRACE_DEVICE_CODE: &str = "trace-device-code-of-the-log-search-8830";
const TRACE_REQUEST: &str = "TRACE-REQUEST-TEXT-7741";

fn trace_request() -> ChatRequest {
    let mut asked = request("abacusai");
    asked.messages[0].content = TRACE_REQUEST.to_owned();
    asked
}

fn fixture_record(fixture: &Fixture) -> crate::cli_tools::record::Record {
    crate::cli_tools::record::Record::new(VaultPaths::new(fixture.dir.path()).records_dir("stub"))
}

// ---- Spec 102: Abacus' own web tools ----

/// The two lines 2.10.23 writes when it used its server-side web search and page fetch
/// (spec 102 research R4).
const OWN_WEB_SEARCH: &str = r#"{"type":"event","event":{"type":"web_search_results","query":"Rust","resultType":"web","results":[]}}"#;
const OWN_PAGE_FETCH: &str = r#"{"type":"event","event":{"type":"collapsible","content":"Looked at https://example.org","isSpinny":true,"title":"Web Access"}}"#;

/// A context that records every event the adapter emits.
fn recording(fixture: &Fixture, events: Arc<Mutex<Vec<(String, Value)>>>) -> DelegateChatContext {
    DelegateChatContext {
        emit: Arc::new(move |event: &str, payload: Value| {
            events.lock().unwrap().push((event.to_owned(), payload));
        }),
        ..fixture.context()
    }
}
