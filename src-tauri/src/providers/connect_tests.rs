//! Tests for `watch_claude_auto_completion` — the background watcher that
//! fixes the deadlock where a Claude connect flow's token, once the browser
//! round-trip redeemed it on its own, sat unread forever because nothing
//! called the session's event channel again until a manual code submission
//! that (per research.md §5's now-disproven assumption) was never going to
//! come. Uses `ClaudeConnectSession::new_for_test` (a real session shape
//! around an injected channel) rather than a real PTY/`claude` process —
//! no real network or subprocess I/O.

use std::sync::Arc;

use tokio::sync::{mpsc, Notify};

use crate::adapters::cli_delegate::connect_claude::{ClaudeConnectSession, ReaderEvent};
use crate::adapters::cli_delegate::DelegateVendor;

use super::connect::{
    watch_claude_auto_completion, write_delegate_provider, ClaudeAutoCompleteOutcome,
    ConnectCliDelegateArgs, DelegateConnectProgress, DelegateConnectState, SignInTarget,
};

fn new_account(name: &str) -> SignInTarget {
    SignInTarget::New { name: name.into() }
}

#[test]
fn a_second_sign_in_of_a_vendor_is_refused_until_the_first_is_cancelled() {
    let state = DelegateConnectState::new();
    let vendor = DelegateVendor::Abacus;
    let first = state.begin(vendor, new_account("a")).expect("first");

    assert!(state.begin(vendor, new_account("b")).is_err());
    let other = state.begin(DelegateVendor::Codex, new_account("c"));
    assert!(other.is_ok(), "another vendor does not wait");

    assert!(state.cancel(vendor));
    assert!(first.cancel.is_cancelled());
    let second = state.begin(vendor, new_account("b")).expect("second");
    drop(first);
    assert_eq!(
        state.submission(vendor).map(|(id, _)| id),
        Some(second.id),
        "the ended sign-in leaves the newer one"
    );
}

#[test]
fn a_sign_in_that_is_writing_cannot_be_cancelled_and_counts_for_its_account_only() {
    let state = DelegateConnectState::new();
    let vendor = DelegateVendor::Claude;
    let account = uuid::Uuid::new_v4();
    let slot = state
        .begin(vendor, SignInTarget::Existing(account))
        .expect("begin");

    assert!(state.is_connecting(account));
    assert!(!state.is_connecting(uuid::Uuid::new_v4()));
    assert_eq!(
        state.begin_writing(vendor, slot.id),
        Some(SignInTarget::Existing(account))
    );
    assert!(!state.cancel(vendor));
    drop(slot);
    assert!(!state.is_connecting(account));
}

#[test]
fn connect_debug_outputs_redact_email_and_user_code() {
    let args = ConnectCliDelegateArgs {
        vendor: "abacusai".into(),
        name: "Abacus AI".into(),
        provider_id: None,
        email: Some("person@example.invalid".into()),
    };
    let progress = DelegateConnectProgress {
        provider_id: None,
        vendor: "abacusai",
        status: "awaiting_browser",
        url: Some("https://signin.example.invalid/device".into()),
        code: Some("SECRET-CODE".into()),
        message: None,
    };

    let printed = format!("{args:?} {progress:?}");
    assert!(!printed.contains("person@example.invalid"));
    assert!(!printed.contains("SECRET-CODE"));
    assert!(printed.contains("[redacted]"));
}

#[tokio::test]
/// Completes the pending flow when the browser round-trip produces a token.
async fn completes_when_the_token_arrives_without_a_manual_submission() {
    let (tx, rx) = mpsc::unbounded_channel();
    let token_ready = Arc::new(Notify::new());
    let session = ClaudeConnectSession::new_for_test(rx, token_ready.clone());
    let session_id = session.id();
    let state = DelegateConnectState::new();
    *state.pending_claude.lock().await = Some(session);

    // Mirrors the reader thread's own order: push the event, then notify.
    tx.send(ReaderEvent::Token("sk-ant-oat01-test".into()))
        .unwrap();
    token_ready.notify_one();

    match watch_claude_auto_completion(&state, session_id, token_ready).await {
        ClaudeAutoCompleteOutcome::Completed(token) => {
            assert_eq!(token, b"sk-ant-oat01-test");
        }
        _ => panic!("expected the auto-completion to complete with the token"),
    }
    assert!(
        state.pending_claude.lock().await.is_none(),
        "the completed session must be taken out of the pending slot"
    );
    // The credential is not written yet: a sign-out must not see an idle vendor in this gap.
}

#[tokio::test]
async fn drains_url_before_token_with_a_single_notification() {
    let (tx, rx) = mpsc::unbounded_channel();
    let token_ready = Arc::new(Notify::new());
    let session = ClaudeConnectSession::new_for_test(rx, token_ready.clone());
    let session_id = session.id();
    let state = DelegateConnectState::new();
    *state.pending_claude.lock().await = Some(session);

    tx.send(ReaderEvent::Url("https://example.test/oauth".into()))
        .unwrap();
    tx.send(ReaderEvent::Token("sk-ant-oat01-test".into()))
        .unwrap();
    token_ready.notify_one();

    let outcome = watch_claude_auto_completion(&state, session_id, token_ready).await;
    assert!(matches!(
        outcome,
        ClaudeAutoCompleteOutcome::Completed(token) if token == b"sk-ant-oat01-test"
    ));
}

#[tokio::test]
/// Leaves state unchanged when manual submission has already consumed the session.
async fn is_a_no_op_when_a_manual_submission_already_completed_the_flow() {
    let (_tx, rx) = mpsc::unbounded_channel::<ReaderEvent>();
    let token_ready = Arc::new(Notify::new());
    let session = ClaudeConnectSession::new_for_test(rx, token_ready.clone());
    let session_id = session.id();
    let state = DelegateConnectState::new();
    // Simulates `submit_cli_delegate_code` having already `guard.take()`n
    // the session and completed successfully, leaving `pending_claude`
    // empty — the manual path won this race.
    drop(session);

    token_ready.notify_one();
    let outcome = watch_claude_auto_completion(&state, session_id, token_ready).await;
    assert!(matches!(outcome, ClaudeAutoCompleteOutcome::Superseded));
}

#[tokio::test]
/// Leaves a newer pending attempt intact when an older watcher wakes up.
async fn is_a_no_op_when_a_later_connect_attempt_replaced_the_session() {
    let (_stale_tx, stale_rx) = mpsc::unbounded_channel::<ReaderEvent>();
    let stale_token_ready = Arc::new(Notify::new());
    let stale_session = ClaudeConnectSession::new_for_test(stale_rx, stale_token_ready.clone());
    let stale_id = stale_session.id();
    drop(stale_session);

    let (_tx, rx) = mpsc::unbounded_channel::<ReaderEvent>();
    let newer_session = ClaudeConnectSession::new_for_test(rx, Arc::new(Notify::new()));
    let state = DelegateConnectState::new();
    *state.pending_claude.lock().await = Some(newer_session);

    stale_token_ready.notify_one();
    let outcome = watch_claude_auto_completion(&state, stale_id, stale_token_ready).await;
    assert!(matches!(outcome, ClaudeAutoCompleteOutcome::Superseded));
    assert!(
        state.pending_claude.lock().await.is_some(),
        "the newer, still-pending session must be left alone"
    );
}

#[tokio::test]
/// Reports failure and clears the session when the flow ends without a token.
async fn reports_failure_when_the_flow_ends_without_a_token() {
    let (tx, rx) = mpsc::unbounded_channel();
    let token_ready = Arc::new(Notify::new());
    let session = ClaudeConnectSession::new_for_test(rx, token_ready.clone());
    let session_id = session.id();
    let state = DelegateConnectState::new();
    *state.pending_claude.lock().await = Some(session);

    tx.send(ReaderEvent::Eof).unwrap();
    token_ready.notify_one();

    let outcome = watch_claude_auto_completion(&state, session_id, token_ready).await;
    assert!(matches!(outcome, ClaudeAutoCompleteOutcome::Failed(_)));
    assert!(state.pending_claude.lock().await.is_none());
}

#[tokio::test]
async fn a_connected_delegate_row_stores_no_address_and_a_reconnect_keeps_it_so() {
    use super::providers_tests::open_vault;
    use crate::storage::providers::{self as providers_store, ProviderKind};
    use crate::storage::query;
    use crate::vault_gate::VaultGate;

    let dir = tempfile::tempdir().expect("tmp dir");
    let db = open_vault(dir.path());
    let gate = VaultGate::new()
        .vault_db(Arc::clone(&db))
        .expect("vault gate");

    let first = write_delegate_provider(&gate, "codex", &new_account("Codex"), b"one".to_vec())
        .await
        .expect("connected");
    assert_eq!(first.kind, ProviderKind::CliDelegate);
    assert_eq!(first.base_url, None);

    let mut legacy = first.clone();
    legacy.base_url = Some("/usr/local/bin/codex".into());
    db.write(move |tx| {
        providers_store::update_provider(tx, &legacy)?;
        Ok(())
    })
    .expect("seed a legacy row with a program path");

    let again = write_delegate_provider(
        &gate,
        "codex",
        &SignInTarget::Existing(first.id),
        b"two".to_vec(),
    )
    .await
    .expect("reconnected");
    assert_eq!(again.id, first.id, "a reconnect updates the row in place");
    assert_eq!(again.base_url, None);

    let rows = query::read(&db, |r| {
        Ok(providers_store::list_providers(r).expect("list"))
    })
    .expect("read");
    assert_eq!(rows.len(), 1);
}

// The watcher confirms the version the flow ran when the token arrives on its own, and only then
// (spec 094 FR-022).

fn runtime_with_a_version(
    dir: &tempfile::TempDir,
) -> (
    crate::cli_tools::runtime::DelegateRuntime,
    std::path::PathBuf,
) {
    let version_dir = crate::instances::vault_paths::VaultPaths::new(dir.path())
        .cli_tool_dir("stub", "claude")
        .join("1.0.0");
    std::fs::create_dir_all(&version_dir).unwrap();
    (
        crate::cli_tools::runtime::DelegateRuntime::for_stub_version("claude", dir.path(), "1.0.0"),
        version_dir,
    )
}

#[tokio::test]
async fn a_token_that_arrives_on_its_own_confirms_the_version_the_flow_ran() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, version_dir) = runtime_with_a_version(&dir);
    let (tx, rx) = mpsc::unbounded_channel();
    let token_ready = Arc::new(Notify::new());
    let session = ClaudeConnectSession::new_for_test_with(rx, token_ready.clone(), Some(runtime));
    let session_id = session.id();
    let state = DelegateConnectState::new();
    *state.pending_claude.lock().await = Some(session);
    tx.send(ReaderEvent::Token("sk-ant-oat01-test".into()))
        .unwrap();
    token_ready.notify_one();

    let outcome = watch_claude_auto_completion(&state, session_id, token_ready).await;

    assert!(matches!(outcome, ClaudeAutoCompleteOutcome::Completed(_)));
    assert!(version_dir.join(".confirmed").is_file());
}

#[tokio::test]
async fn a_flow_that_ends_on_its_own_without_a_token_confirms_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (runtime, version_dir) = runtime_with_a_version(&dir);
    let (tx, rx) = mpsc::unbounded_channel();
    let token_ready = Arc::new(Notify::new());
    let session = ClaudeConnectSession::new_for_test_with(rx, token_ready.clone(), Some(runtime));
    let session_id = session.id();
    let state = DelegateConnectState::new();
    *state.pending_claude.lock().await = Some(session);
    tx.send(ReaderEvent::Eof).unwrap();
    token_ready.notify_one();

    let outcome = watch_claude_auto_completion(&state, session_id, token_ready).await;

    assert!(matches!(outcome, ClaudeAutoCompleteOutcome::Failed(_)));
    assert!(!version_dir.join(".confirmed").exists());
}

// The rows of the accounts of one vendor (spec 128).

#[tokio::test]
async fn a_new_account_leaves_the_first_row_untouched_and_gets_a_number() {
    use super::providers_tests::open_vault;
    use crate::storage::providers as providers_store;
    use crate::vault_gate::VaultGate;

    let dir = tempfile::tempdir().expect("tmp dir");
    let db = open_vault(dir.path());
    let gate = VaultGate::new()
        .vault_db(Arc::clone(&db))
        .expect("vault gate");
    let first = write_delegate_provider(&gate, "claude", &new_account("Claude"), b"a".to_vec())
        .await
        .expect("first");
    let second = write_delegate_provider(&gate, "claude", &new_account("Claude"), b"b".to_vec())
        .await
        .expect("second");

    assert_ne!(first.id, second.id);
    assert_eq!(second.name, "Claude 2");
    let id = first.id;
    let stored = crate::storage::query::read(&db, move |r| {
        Ok(providers_store::get_provider(r, id).expect("get"))
    })
    .expect("read")
    .expect("the first row");
    assert_eq!(stored.name, "Claude");
    assert_eq!(stored.credentials.as_deref(), Some(&b"a"[..]));
}

#[tokio::test]
async fn a_sign_in_for_a_removed_or_foreign_account_creates_nothing() {
    use super::providers_tests::open_vault;
    use crate::vault_gate::VaultGate;

    let dir = tempfile::tempdir().expect("tmp dir");
    let db = open_vault(dir.path());
    let gate = VaultGate::new()
        .vault_db(Arc::clone(&db))
        .expect("vault gate");
    let codex = write_delegate_provider(&gate, "codex", &new_account("Codex"), b"a".to_vec())
        .await
        .expect("codex");

    for target in [uuid::Uuid::new_v4(), codex.id] {
        let result = write_delegate_provider(
            &gate,
            "claude",
            &SignInTarget::Existing(target),
            b"b".to_vec(),
        )
        .await;
        assert!(result.is_err(), "{target}");
    }
    let rows = crate::storage::query::read(&db, |r| {
        Ok(crate::storage::providers::list_providers(r).expect("list"))
    })
    .expect("read");
    assert_eq!(rows.len(), 1);
}
