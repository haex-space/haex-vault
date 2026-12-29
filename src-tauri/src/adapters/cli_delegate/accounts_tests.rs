//! Two accounts of one vendor each run with their own sign-in (spec 128, SC-001): one after the
//! other and at the same time, on the runtime of one vault. Abacus reads its sign-in from the
//! password manager; that half is in `abacus_models_tests.rs`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::{codex_models, CliDelegateAdapter, DelegateChatContext, DelegateVendor};
use crate::adapters::{ChatMessage, ChatRequest, ChatRole, ProviderAdapter};
use crate::cli_tools::runtime::DelegateRuntime;

/// A stub of its own per account, which writes the sign-in it was given to `seen`.
fn stub(dir: &Path, account: usize, record: &str) -> (PathBuf, PathBuf) {
    let program = dir.join(format!("stub-{account}"));
    let seen = dir.join(format!("seen-{account}"));
    let script = format!("#!/bin/sh\n{{ {record}; }} >> '{}' 2>&1\n", seen.display());
    fs::write(&program, script).expect("write stub");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("chmod stub");
    (program, seen)
}

async fn claude_run(dir: &Path, program: &Path, account: usize, token: &str) {
    let adapter = CliDelegateAdapter::new(
        DelegateVendor::Claude,
        token.as_bytes().to_vec(),
        DelegateRuntime::for_stub("claude", program, dir),
        Some(DelegateChatContext {
            children: Default::default(),
            pending_tool_approvals: Default::default(),
            emit: std::sync::Arc::new(|_: &str, _| {}),
            database: None,
            haex: None,
            deny_rules: Vec::new(),
            tools: None,
        }),
    )
    .for_provider(Uuid::from_u128(account as u128 + 1));
    let request = ChatRequest {
        sampling: Default::default(),
        model_id: "claude-delegate".to_owned(),
        thread_id: None,
        system_prompt: None,
        messages: vec![ChatMessage {
            role: ChatRole::User,
            attachments: Vec::new(),
            content: "hi".to_owned(),
        }],
        reasoning_requested: false,
        max_new_tokens: None,
        tools: Vec::new(),
        autonomy_mode: Default::default(),
        autonomy_deny: Default::default(),
        reasoning_option: Default::default(),
        capabilities: Default::default(),
    };
    // The stub answers nothing, so the run ends with an error; what it was given is the point.
    if let Ok(mut stream) = adapter.stream_chat(request).await {
        while stream.next().await.is_some() {}
    }
}

#[tokio::test]
async fn two_claude_accounts_run_with_their_own_token() {
    let dir = tempfile::tempdir().expect("tempdir");
    let record = "cat >/dev/null; echo \"$CLAUDE_CODE_OAUTH_TOKEN\"";
    let (program_a, seen_a) = stub(dir.path(), 0, record);
    let (program_b, seen_b) = stub(dir.path(), 1, record);
    let run_a = || claude_run(dir.path(), &program_a, 0, "token-a");
    let run_b = || claude_run(dir.path(), &program_b, 1, "token-b");

    run_a().await;
    run_b().await;
    tokio::join!(run_a(), run_b());

    assert_eq!(fs::read_to_string(seen_a).unwrap(), "token-a\ntoken-a\n");
    assert_eq!(fs::read_to_string(seen_b).unwrap(), "token-b\ntoken-b\n");
}

#[tokio::test]
async fn two_codex_accounts_run_with_their_own_auth_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let record = "cat \"$CODEX_HOME/auth.json\"; echo";
    let (program_a, seen_a) = stub(dir.path(), 0, record);
    let (program_b, seen_b) = stub(dir.path(), 1, record);
    // The stub ends at once, so the listing fails; what it was given is the point.
    let list = |program: &Path, auth: &str| {
        let runtime = DelegateRuntime::for_stub("codex", program, dir.path());
        codex_models::list_models(runtime, auth.as_bytes().to_vec(), Default::default(), None)
    };

    let _ = list(&program_a, "auth-a").await;
    let _ = list(&program_b, "auth-b").await;
    let _ = tokio::join!(list(&program_a, "auth-a"), list(&program_b, "auth-b"));

    assert_eq!(fs::read_to_string(seen_a).unwrap(), "auth-a\nauth-a\n");
    assert_eq!(fs::read_to_string(seen_b).unwrap(), "auth-b\nauth-b\n");
}
