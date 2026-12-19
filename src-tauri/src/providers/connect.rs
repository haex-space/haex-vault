//! `connect_cli_delegate`/`submit_cli_delegate_code` Tauri commands (spec
//! 007-cli-delegate US2) — acquires a `cli_delegate` credential without ever
//! touching host-level `claude`/`codex` login state (research.md §3/§5).
//!
//! The two vendors have different acquisition shapes (research.md §5):
//! `codex login --device-auth` is plain-text and completes end-to-end inside
//! one command; `claude setup-token` needs a real pty and pauses after
//! showing the OAuth URL. The current Anthropic OAuth page never shows a
//! code to paste back (only research.md §5's never-verified assumption that
//! it would), so completion is primarily automatic: `connect_cli_delegate`
//! spawns a background watcher (`watch_claude_auto_completion`) that
//! detects the token once the browser round-trip finishes on its own.
//! `submit_cli_delegate_code` still exists as a fallback for a code shown by
//! some other `claude` CLI version/build.

use std::fmt;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::adapters::cli_delegate::connect_claude::{
    start_claude_connect, submit_claude_code, ClaudeConnectSession,
};
use crate::adapters::cli_delegate::connect_codex::run_device_auth;
use crate::adapters::cli_delegate::DelegateVendor;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::vault_gate::VaultGate;

use super::{map_adapter_error, ProviderPayload};

mod abacus_command;
mod claude_completion;
mod provider_row;

use abacus_command::connect_abacus_command;
use claude_completion::spawn_claude_auto_completion;
#[cfg(test)]
pub(super) use claude_completion::{watch_claude_auto_completion, ClaudeAutoCompleteOutcome};
use provider_row::upsert_delegate_provider;
pub(super) use provider_row::write_delegate_provider;

pub const DELEGATE_CONNECT_PROGRESS_EVENT: &str = "delegate-connect-progress";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct DelegateConnectProgress {
    pub(super) vendor: &'static str,
    pub(super) status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) message: Option<String>,
}

impl fmt::Debug for DelegateConnectProgress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DelegateConnectProgress")
            .field("vendor", &self.vendor)
            .field("status", &self.status)
            .field("url", &self.url)
            .field("code", &self.code.as_ref().map(|_| "[redacted]"))
            .field("message", &self.message)
            .finish()
    }
}

fn emit_progress(app: &AppHandle, progress: DelegateConnectProgress) {
    if let Err(error) = app.emit(DELEGATE_CONNECT_PROGRESS_EVENT, progress) {
        log::warn!("emit {DELEGATE_CONNECT_PROGRESS_EVENT} failed: {error}");
    }
}

/// Holds a paused Claude connect flow between `connect_cli_delegate`,
/// `submit_cli_delegate_code`, and the background `watch_claude_auto_completion`
/// task (contracts/tauri-commands.md). Only one flow can be pending at a
/// time; starting a new `connect_cli_delegate(claude)` call implicitly
/// abandons any previous unsubmitted flow — its PTY child is killed by
/// `ClaudeConnectSession`'s `Drop`, and the old watcher notices via its
/// session id no longer matching (`watch_claude_auto_completion`).
///
/// `pending_claude` is `pub(super)` (not private) so `connect_tests` can
/// seed and inspect it directly with a `ClaudeConnectSession` test double,
/// without a real PTY/`claude` process.
#[derive(Default)]
pub struct DelegateConnectState {
    pub(super) pending_claude: AsyncMutex<Option<ClaudeConnectSession>>,
    /// The sign-in of Abacus that is waiting for the person (spec 096): ended by
    /// `cancel_cli_delegate_connect`, by a newer sign-in, or when it ends by itself.
    pub(super) abacus: std::sync::Mutex<Option<AbacusCancellation>>,
    /// Claude Code sign-ins that have their token and are writing it down: the session has left
    /// `pending_claude`, the credential is not yet stored. A sign-out in that gap would clear what
    /// the completion then restores, so the vendor still counts as connecting.
    completing_claude: std::sync::atomic::AtomicUsize,
}

pub(super) struct AbacusCancellation {
    pub(super) id: Uuid,
    pub(super) token: CancellationToken,
}

impl DelegateConnectState {
    pub fn new() -> Self {
        Self::default()
    }

    /// The token of a new Abacus sign-in; one that was still waiting is ended.
    pub(super) fn begin_abacus(&self) -> (Uuid, CancellationToken) {
        let id = Uuid::new_v4();
        let token = CancellationToken::new();
        let mut slot = self.abacus.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(previous) = slot.replace(AbacusCancellation {
            id,
            token: token.clone(),
        }) {
            previous.token.cancel();
        }
        (id, token)
    }

    /// Clears a completed sign-in only if it still owns the slot. A newer connect may have
    /// replaced it while this command was returning from the vault gate.
    pub(super) fn finish_abacus(&self, id: Uuid) {
        let mut slot = self.abacus.lock().unwrap_or_else(|p| p.into_inner());
        if slot.as_ref().is_some_and(|active| active.id == id) {
            slot.take();
        }
    }

    /// Marks a Claude Code sign-in as writing its credential; call it while the session is still
    /// in `pending_claude` and [`Self::end_claude_completion`] once the write has ended.
    pub(super) fn begin_claude_completion(&self) {
        self.completing_claude
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    pub(super) fn end_claude_completion(&self) {
        // Not `fetch_update`: the toolchain of CI renames it to `try_update`, and a compare-and-swap
        // loop reads the same on every version. The count never goes below zero.
        use std::sync::atomic::Ordering::SeqCst;
        let mut now = self.completing_claude.load(SeqCst);
        while now > 0 {
            match self
                .completing_claude
                .compare_exchange_weak(now, now - 1, SeqCst, SeqCst)
            {
                Ok(_) => break,
                Err(seen) => now = seen,
            }
        }
    }

    /// Whether a sign-in of `vendor` is waiting for the person or writing its credential. A Claude
    /// Code sign-in that cannot be looked at because another call holds it counts as waiting.
    pub(crate) fn is_connecting(&self, vendor: &str) -> bool {
        match DelegateVendor::parse(vendor) {
            Some(DelegateVendor::Abacus) => self
                .abacus
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .is_some(),
            Some(DelegateVendor::Claude) => {
                self.completing_claude
                    .load(std::sync::atomic::Ordering::SeqCst)
                    > 0
                    || self
                        .pending_claude
                        .try_lock()
                        .map_or(true, |pending| pending.is_some())
            }
            _ => false,
        }
    }

    /// Ends the sign-in of Abacus that is waiting, if any. Idempotent.
    pub(super) fn cancel_abacus(&self) {
        let mut slot = self.abacus.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(active) = slot.take() {
            active.token.cancel();
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectCliDelegateArgs {
    pub vendor: String,
    pub name: String,
    /// The e-mail address of the Abacus account; required for `abacusai`, unused otherwise.
    #[serde(default)]
    pub email: Option<String>,
}

impl fmt::Debug for ConnectCliDelegateArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectCliDelegateArgs")
            .field("vendor", &self.vendor)
            .field("name", &self.name)
            .field("email", &self.email.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

/// `rename_all = "snake_case"` (not `camelCase`) so the `status` tag value
/// matches `delegate-connect-progress`'s own snake_case status vocabulary
/// (`awaiting_code`, `awaiting_browser`, `success`) — `AwaitingCode` would
/// otherwise serialize its tag as `"awaitingCode"`, inconsistent with the
/// event and with contracts/tauri-commands.md.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum ConnectCliDelegateResult {
    AwaitingCode { vendor: &'static str },
    Connected { provider: ProviderPayload },
}

/// Starts the connect flow (contracts/tauri-commands.md). For `codex` this
/// runs the whole flow and returns `Connected`; for `claude` it returns as
/// soon as the OAuth URL is known, and the flow is completed by a later
/// `submit_cli_delegate_code` call.
#[tauri::command]
pub async fn connect_cli_delegate(
    app: AppHandle,
    state: State<'_, AppState>,
    gate: State<'_, VaultGate>,
    connect_state: State<'_, DelegateConnectState>,
    args: ConnectCliDelegateArgs,
) -> Result<ConnectCliDelegateResult> {
    let vendor = DelegateVendor::parse(&args.vendor).ok_or_else(|| HaexError::InvalidInput {
        reason: format!("unknown cli_delegate vendor \"{}\"", args.vendor),
    })?;

    match vendor {
        DelegateVendor::Claude => {
            // The vault's own installation; without one the flow ends here with the install action
            // (spec 094 FR-004), never with a copy from the host.
            let runtime = delegate_runtime(&app, &state, "claude")?;
            runtime
                .record
                .append("connect_started", &[("vendor", "claude")]);
            let (session, url) = match gate
                .run(start_claude_connect(&runtime, gate.children()))
                .await
            {
                Ok(Ok(result)) => result,
                Ok(Err(error)) => {
                    runtime
                        .record
                        .append("connect_failed", &[("vendor", "claude")]);
                    return Err(map_adapter_error(error));
                }
                Err(error) => {
                    runtime
                        .record
                        .append("connect_failed", &[("vendor", "claude")]);
                    return Err(error);
                }
            };
            let session_id = session.id();
            let token_ready = session.token_ready();
            *connect_state.pending_claude.lock().await = Some(session);
            emit_progress(
                &app,
                DelegateConnectProgress {
                    vendor: "claude",
                    status: "awaiting_code",
                    url: Some(url),
                    code: None,
                    message: None,
                },
            );
            spawn_claude_auto_completion(app.clone(), args.name, session_id, token_ready);
            Ok(ConnectCliDelegateResult::AwaitingCode { vendor: "claude" })
        }
        DelegateVendor::Codex => {
            let runtime = delegate_runtime(&app, &state, "codex")?;
            runtime
                .record
                .append("connect_started", &[("vendor", "codex")]);
            let app_for_prompt = app.clone();
            let credentials = match gate
                .run(run_device_auth(&runtime, &gate.children(), move |prompt| {
                    emit_progress(
                        &app_for_prompt,
                        DelegateConnectProgress {
                            vendor: "codex",
                            status: "awaiting_browser",
                            url: Some(prompt.url.clone()),
                            code: Some(prompt.code.clone()),
                            message: None,
                        },
                    );
                }))
                .await
            {
                Ok(Ok(credentials)) => credentials,
                Ok(Err(error)) => {
                    runtime
                        .record
                        .append("connect_failed", &[("vendor", "codex")]);
                    return Err(map_adapter_error(error));
                }
                Err(error) => {
                    runtime
                        .record
                        .append("connect_failed", &[("vendor", "codex")]);
                    return Err(error);
                }
            };

            let provider =
                match upsert_delegate_provider(&app, &state, "codex", args.name, credentials).await
                {
                    Ok(provider) => provider,
                    Err(error) => {
                        runtime
                            .record
                            .append("connect_failed", &[("vendor", "codex")]);
                        return Err(error);
                    }
                };
            runtime
                .record
                .append("connect_finished", &[("vendor", "codex")]);
            emit_progress(
                &app,
                DelegateConnectProgress {
                    vendor: "codex",
                    status: "success",
                    url: None,
                    code: None,
                    message: None,
                },
            );
            Ok(ConnectCliDelegateResult::Connected {
                provider: provider.into(),
            })
        }
        DelegateVendor::Abacus => {
            connect_abacus_command(&app, &state, &gate, &connect_state, args).await
        }
    }
}

/// Stops the sign-in of `vendor` that is waiting for the person (the dialog was closed). Idempotent;
/// the flows of Claude Code and Codex end with their processes and need nothing.
#[tauri::command]
pub async fn cancel_cli_delegate_connect(
    connect_state: State<'_, DelegateConnectState>,
    vendor: String,
) -> Result<()> {
    if DelegateVendor::parse(&vendor) == Some(DelegateVendor::Abacus) {
        connect_state.cancel_abacus();
    }
    Ok(())
}

/// The delegate vendors that are not offered under the approving posture because it is not yet
/// shown that every tool of theirs asks first (spec 096 plan D6, FR-010). The model picker and the
/// settings page say why.
#[tauri::command]
pub fn cli_delegate_unverified_approvals() -> Vec<String> {
    unverified_vendors(crate::adapters::cli_delegate::abacus_approvals_verified())
}

pub(super) fn unverified_vendors(abacus_verified: bool) -> Vec<String> {
    if abacus_verified {
        Vec::new()
    } else {
        vec![DelegateVendor::Abacus.as_str().to_owned()]
    }
}

/// Appends a connect event to the record of the open vault (spec 094 FR-019). Best effort: a
/// vault that is gone or a record that cannot be written changes nothing.
fn record_connect(app: &AppHandle, event: &'static str, vendor: &'static str) {
    let state = app.state::<AppState>();
    if let Ok(tools) = crate::cli_tools::tools_of_open_vault(app, &state) {
        tools.record().append(event, &[("vendor", vendor)]);
    }
}

/// The runtime of `vendor` in the open vault, or the reason there is none: "not installed in this
/// vault" and "needs reinstall" reach the frontend as `backend unavailable: ...` (spec 094 FR-013).
fn delegate_runtime(
    app: &AppHandle,
    state: &State<'_, AppState>,
    vendor: &str,
) -> Result<crate::cli_tools::runtime::DelegateRuntime> {
    crate::cli_tools::tools_of_open_vault(app, state)?
        .runtime(vendor)
        .map_err(|error| {
            map_adapter_error(crate::adapters::AdapterError::Unavailable {
                reason: error.reason(),
            })
        })
}

/// The code of the error a submitted sign-in code that was not accepted ends with; the settings
/// page shows it as its own message.
pub const CODE_REJECTED: &str = "cli_delegate.code_rejected";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitCliDelegateCodeArgs {
    pub code: String,
    pub name: String,
}

/// Completes a Claude connect flow started by `connect_cli_delegate`
/// (contracts/tauri-commands.md). A failure (e.g. a rejected code) ends the flow: the
/// underlying `claude setup-token` answers a bad code with "Press Enter to retry" and a new
/// sign-in, so the user connects again for a new link.
#[tauri::command]
pub async fn submit_cli_delegate_code(
    app: AppHandle,
    state: State<'_, AppState>,
    gate: State<'_, VaultGate>,
    connect_state: State<'_, DelegateConnectState>,
    args: SubmitCliDelegateCodeArgs,
) -> Result<ProviderPayload> {
    let mut guard = connect_state.pending_claude.lock().await;
    let mut session = guard.take().ok_or_else(|| HaexError::InvalidInput {
        reason: "no claude connect flow is currently awaiting a code".into(),
    })?;

    let token = match gate
        .run(submit_claude_code(&mut session, &args.code))
        .await?
    {
        Ok(token) => token,
        Err(error) => {
            // The flow ends with a failed submit: after a code that was not accepted the program
            // waits for Enter to start another sign-in, so this session cannot take the next
            // code. Dropping it stops the program; the user connects again for a new link.
            drop(session);
            return Err(match error {
                crate::adapters::AdapterError::InvalidCredentials => HaexError::InvalidInput {
                    reason: format!("{CODE_REJECTED}: the sign-in code was not accepted"),
                },
                other => map_adapter_error(other),
            });
        }
    };
    // Counted before the session's slot is let go, so there is no moment a sign-out sees neither.
    connect_state.begin_claude_completion();
    drop(guard);

    let persisted = upsert_delegate_provider(&app, &state, "claude", args.name, token).await;
    connect_state.end_claude_completion();
    let provider = match persisted {
        Ok(provider) => provider,
        Err(error) => {
            record_connect(&app, "connect_failed", "claude");
            return Err(error);
        }
    };
    record_connect(&app, "connect_finished", "claude");
    emit_progress(
        &app,
        DelegateConnectProgress {
            vendor: "claude",
            status: "success",
            url: None,
            code: None,
            message: None,
        },
    );
    Ok(provider.into())
}
