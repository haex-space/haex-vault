//! Two accounts of one vendor each run with their own sign-in (spec 128, SC-001): one after the
//! other and at the same time, on the runtime of one vault. Abacus reads its sign-in from the
//! password manager; that half is in `abacus_models_tests.rs`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use uuid::Uuid;

use super::haex_mcp::{HaexAccess, HaexServer};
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

/// Records the profile subjects asked for; it hands out no server.
#[derive(Default)]
pub(super) struct Subjects(pub(super) Mutex<Vec<String>>);

#[async_trait]
impl HaexAccess for Subjects {
    async fn server_for(
        &self,
        _vendor: DelegateVendor,
        _thread: Option<Uuid>,
        model: &str,
    ) -> Result<HaexServer, String> {
        self.0.lock().expect("subjects").push(model.to_owned());
        Err("recorded only".to_owned())
    }
}

async fn chat_run(
    vendor: DelegateVendor,
    dir: &Path,
    program: &Path,
    account: usize,
    sign_in: &str,
) {
    let subjects = Arc::new(Subjects::default());
    let id = Uuid::from_u128(account as u128 + 1);
    let adapter = CliDelegateAdapter::new(
        vendor,
        sign_in.as_bytes().to_vec(),
        DelegateRuntime::for_stub(vendor.as_str(), program, dir),
        Some(DelegateChatContext {
            children: Default::default(),
            pending_tool_approvals: Default::default(),
            emit: std::sync::Arc::new(|_: &str, _| {}),
            database: None,
            haex: Some(subjects.clone()),
            deny_rules: Vec::new(),
            tools: None,
        }),
    )
    .for_provider(id);
    let request = ChatRequest {
        sampling: Default::default(),
        model_id: format!("{}-delegate", vendor.as_str()),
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
    assert_eq!(
        *subjects.0.lock().expect("subjects"),
        [format!("{id}:{}-delegate", vendor.as_str())],
        "the run resolves its own account's profile"
    );
}

#[tokio::test]
async fn two_claude_accounts_run_with_their_own_token() {
    let dir = tempfile::tempdir().expect("tempdir");
    let record = "cat >/dev/null; echo \"$CLAUDE_CODE_OAUTH_TOKEN\"";
    let (program_a, seen_a) = stub(dir.path(), 0, record);
    let (program_b, seen_b) = stub(dir.path(), 1, record);
    let run_a = || chat_run(DelegateVendor::Claude, dir.path(), &program_a, 0, "token-a");
    let run_b = || chat_run(DelegateVendor::Claude, dir.path(), &program_b, 1, "token-b");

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

#[tokio::test]
async fn two_codex_chats_run_with_their_own_auth_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let record = "cat \"$CODEX_HOME/auth.json\"; echo";
    let (program_a, seen_a) = stub(dir.path(), 0, record);
    let (program_b, seen_b) = stub(dir.path(), 1, record);
    let run_a = || chat_run(DelegateVendor::Codex, dir.path(), &program_a, 0, "auth-a");
    let run_b = || chat_run(DelegateVendor::Codex, dir.path(), &program_b, 1, "auth-b");

    run_a().await;
    run_b().await;
    tokio::join!(run_a(), run_b());

    assert_eq!(fs::read_to_string(seen_a).unwrap(), "auth-a\nauth-a\n");
    assert_eq!(fs::read_to_string(seen_b).unwrap(), "auth-b\nauth-b\n");
}

/// SC-003: a row as the version before wrote it is used as it is, without a new sign-in.
#[tokio::test]
async fn a_claude_and_a_codex_account_from_before_run_without_a_new_sign_in() {
    use crate::providers::account_names::store_resolved_names;
    use crate::storage::providers::{self as storage, Provider, ProviderCapability, ProviderKind};

    let (_vault_dir, db) = crate::passwords::test_support::open_test_vault();
    let db = crate::vault_gate::VaultGate::new()
        .vault_db(std::sync::Arc::new(db))
        .expect("vault gate");
    for (vendor, record) in [
        (
            DelegateVendor::Claude,
            "cat >/dev/null; echo \"$CLAUDE_CODE_OAUTH_TOKEN\"",
        ),
        (DelegateVendor::Codex, "cat \"$CODEX_HOME/auth.json\"; echo"),
    ] {
        let before = Provider {
            id: Uuid::new_v4(),
            kind: ProviderKind::CliDelegate,
            adapter: Some(vendor.as_str().to_owned()),
            name: "Name".to_owned(),
            base_url: None,
            credentials: Some(b"sign-in-from-before".to_vec()),
            created_at: 0,
            capability: ProviderCapability::Chat,
            enabled: true,
            display_name: None,
        };
        let id = before.id;
        db.write(move |tx| {
            storage::insert_provider(tx, &before)?;
            // What opening the vault does to the rows.
            store_resolved_names(tx)?;
            Ok(())
        })
        .await
        .expect("row");
        let row = db
            .read(move |r| storage::get_provider(r, id))
            .await
            .expect("read")
            .expect("row");
        let dir = tempfile::tempdir().expect("tempdir");
        let (program, seen) = stub(dir.path(), 0, record);
        let credentials = String::from_utf8(row.credentials.expect("kept")).expect("text");

        chat_run(vendor, dir.path(), &program, 0, &credentials).await;

        assert_eq!(fs::read_to_string(seen).unwrap(), "sign-in-from-before\n");
    }
}
