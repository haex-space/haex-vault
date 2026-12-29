//! Waits for a Claude connect session to reach a terminal state and completes the connection in the background.

use super::{
    emit_progress, record_connect, upsert_delegate_provider, DelegateConnectProgress,
    DelegateConnectState,
};
use crate::adapters::cli_delegate::connect_claude::TerminalOutcome;
use crate::adapters::cli_delegate::DelegateVendor;
use crate::state::AppState;
use crate::vault_gate::VaultGate;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;
use uuid::Uuid;

/// Outcome of [`watch_claude_auto_completion`].
pub(in super::super) enum ClaudeAutoCompleteOutcome {
    /// The token arrived; `Vec<u8>` is the credential blob to persist.
    Completed(Vec<u8>),
    /// The flow ended (PTY EOF or a reader error) before ever producing a
    /// token — the underlying process is gone, so no code submission could
    /// complete it either.
    Failed(String),
    /// Another caller already claimed the session (a manual
    /// `submit_cli_delegate_code` call finished first), or a later
    /// `connect_cli_delegate(claude)` call replaced it — nothing to do.
    Superseded,
}

/// Waits for a Claude connect session to reach a terminal state without a
/// manual `submit_cli_delegate_code` call — the fix for the deadlock where
/// nothing ever read the session's event channel again once
/// `connect_cli_delegate` returned `AwaitingCode`, so a token produced by
/// the browser round-trip completing on its own sat unread forever.
///
/// Never awaits `events.recv()` directly while holding `connect_state`'s
/// mutex — that would block a concurrent manual `submit_cli_delegate_code`
/// call from ever acquiring the same lock to submit a pasted code,
/// recreating the deadlock this exists to fix, just on the other caller.
/// Instead it waits on `token_ready` (no lock held) and only takes the
/// lock for a brief non-blocking check. `submit_cli_delegate_code` already
/// holds the lock for its whole attempt, so whichever side gets there
/// first "wins": this watcher simply finds `pending_claude` empty (or
/// holding a session from a later, superseding connect attempt) and
/// reports `Superseded`.
pub(in super::super) async fn watch_claude_auto_completion(
    connect_state: &DelegateConnectState,
    session_id: Uuid,
    token_ready: Arc<Notify>,
) -> ClaudeAutoCompleteOutcome {
    loop {
        token_ready.notified().await;
        let mut guard = connect_state.pending_claude.lock().await;
        let Some(session) = guard.as_mut() else {
            return ClaudeAutoCompleteOutcome::Superseded;
        };
        if session.id() != session_id {
            return ClaudeAutoCompleteOutcome::Superseded;
        }
        match session.try_recv_terminal() {
            Some(TerminalOutcome::Token(token)) => {
                session.runtime().confirm_run().await;
                guard.take();
                return ClaudeAutoCompleteOutcome::Completed(token.into_bytes());
            }
            Some(TerminalOutcome::Ended) => {
                guard.take();
                return ClaudeAutoCompleteOutcome::Failed(
                    "claude setup-token ended before producing a token".into(),
                );
            }
            Some(TerminalOutcome::Errored(error)) => {
                guard.take();
                return ClaudeAutoCompleteOutcome::Failed(error);
            }
            None => continue,
        }
    }
}

/// Spawns [`watch_claude_auto_completion`] and, once it resolves, does
/// whatever `connect_cli_delegate`/`submit_cli_delegate_code` would have
/// done on success or failure: upsert the credential and emit the same
/// `success`/`error` `delegate-connect-progress` the frontend already
/// listens for. A `Superseded` outcome emits nothing — the flow that
/// superseded this one owns reporting its own result.
pub(super) fn spawn_claude_auto_completion(
    app: AppHandle,
    sign_in: Uuid,
    session_id: Uuid,
    token_ready: Arc<Notify>,
    provider_id: Option<Uuid>,
) {
    // A closing gate refuses the watcher; the flow is over with the vault then.
    let gate = app.state::<VaultGate>().inner().clone();
    let _ = gate.spawn(async move {
        let connect_state = app.state::<DelegateConnectState>();
        let outcome = watch_claude_auto_completion(&connect_state, session_id, token_ready).await;
        match outcome {
            ClaudeAutoCompleteOutcome::Completed(token) => {
                let vendor = DelegateVendor::Claude;
                // Cancelled in the meantime: the token is not written down.
                let Some(target) = connect_state.begin_writing(vendor, sign_in) else {
                    return;
                };
                let state = app.state::<AppState>();
                let persisted =
                    upsert_delegate_provider(&app, &state, "claude", &target, token).await;
                connect_state.finish(vendor, sign_in);
                let progress = match persisted {
                    Ok(provider) => DelegateConnectProgress {
                        provider_id: Some(provider.id),
                        vendor: "claude",
                        status: "success",
                        url: None,
                        code: None,
                        message: None,
                    },
                    Err(error) => DelegateConnectProgress {
                        provider_id,
                        vendor: "claude",
                        status: "error",
                        url: None,
                        code: None,
                        message: Some(super::super::format_haex_error(&error)),
                    },
                };
                let event = if progress.status == "success" {
                    "connect_finished"
                } else {
                    "connect_failed"
                };
                record_connect(&app, event, "claude");
                emit_progress(&app, progress);
            }
            ClaudeAutoCompleteOutcome::Failed(message) => {
                connect_state.finish(DelegateVendor::Claude, sign_in);
                record_connect(&app, "connect_failed", "claude");
                emit_progress(
                    &app,
                    DelegateConnectProgress {
                        provider_id,
                        vendor: "claude",
                        status: "error",
                        url: None,
                        code: None,
                        message: Some(message),
                    },
                );
            }
            ClaudeAutoCompleteOutcome::Superseded => {}
        }
    });
}
