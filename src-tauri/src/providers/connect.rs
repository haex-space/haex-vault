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
use uuid::Uuid;

use crate::adapters::cli_delegate::connect_claude::{start_claude_connect, submit_claude_code};
use crate::adapters::cli_delegate::connect_codex::run_device_auth;
use crate::adapters::cli_delegate::DelegateVendor;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::vault_gate::VaultGate;

use super::{map_adapter_error, ProviderPayload};

mod abacus_command;
mod claude_completion;
mod provider_row;
mod state;

use abacus_command::connect_abacus_command;
use claude_completion::spawn_claude_auto_completion;
#[cfg(test)]
pub(super) use claude_completion::{watch_claude_auto_completion, ClaudeAutoCompleteOutcome};
use provider_row::upsert_delegate_provider;

pub(super) use provider_row::write_delegate_provider;
pub use state::{DelegateConnectState, SignInTarget};

pub const DELEGATE_CONNECT_PROGRESS_EVENT: &str = "delegate-connect-progress";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct DelegateConnectProgress {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) provider_id: Option<Uuid>,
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectCliDelegateArgs {
    pub vendor: String,
    pub name: String,
    /// The account to sign in; without it the sign-in is for a new one.
    #[serde(default)]
    pub provider_id: Option<Uuid>,
    /// The e-mail address of the Abacus account; required for `abacusai`, unused otherwise.
    #[serde(default)]
    pub email: Option<String>,
}

impl fmt::Debug for ConnectCliDelegateArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectCliDelegateArgs")
            .field("vendor", &self.vendor)
            .field("name", &self.name)
            .field("provider_id", &self.provider_id)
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
    let target = sign_in_target(&state, vendor, &args).await?;

    match vendor {
        DelegateVendor::Claude => {
            let slot = connect_state.begin(vendor, target)?;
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
            {
                let mut pending = connect_state.pending_claude.lock().await;
                // Cancelled while the program was starting: the session is dropped with it.
                if slot.cancel.is_cancelled() {
                    return Err(cancelled(vendor));
                }
                *pending = Some(session);
            }
            let sign_in = slot.keep();
            emit_progress(
                &app,
                DelegateConnectProgress {
                    provider_id: args.provider_id,
                    vendor: "claude",
                    status: "awaiting_code",
                    url: Some(url),
                    code: None,
                    message: None,
                },
            );
            spawn_claude_auto_completion(
                app.clone(),
                sign_in,
                session_id,
                token_ready,
                args.provider_id,
            );
            Ok(ConnectCliDelegateResult::AwaitingCode { vendor: "claude" })
        }
        DelegateVendor::Codex => {
            let slot = connect_state.begin(vendor, target)?;
            let runtime = delegate_runtime(&app, &state, "codex")?;
            runtime
                .record
                .append("connect_started", &[("vendor", "codex")]);
            let app_for_prompt = app.clone();
            let children = gate.children();
            let sign_in = run_device_auth(&runtime, &children, move |prompt| {
                emit_progress(
                    &app_for_prompt,
                    DelegateConnectProgress {
                        provider_id: args.provider_id,
                        vendor: "codex",
                        status: "awaiting_browser",
                        url: Some(prompt.url.clone()),
                        code: Some(prompt.code.clone()),
                        message: None,
                    },
                );
            });
            // Dropping the sign-in ends its program.
            let signed_in = tokio::select! {
                biased;
                () = slot.cancel.cancelled() => return Err(cancelled(vendor)),
                signed_in = gate.run(sign_in) => signed_in,
            };
            let credentials = match signed_in {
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

            let Some(target) = connect_state.begin_writing(vendor, slot.id) else {
                return Err(cancelled(vendor));
            };
            let provider =
                match upsert_delegate_provider(&app, &state, "codex", &target, credentials).await {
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
                    provider_id: Some(provider.id),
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
            connect_abacus_command(&app, &state, &gate, &connect_state, target, args).await
        }
    }
}

/// The account a sign-in is for, checked before anything starts.
async fn sign_in_target(
    state: &State<'_, AppState>,
    vendor: DelegateVendor,
    args: &ConnectCliDelegateArgs,
) -> Result<SignInTarget> {
    let Some(id) = args.provider_id else {
        return Ok(SignInTarget::New {
            name: args.name.clone(),
        });
    };
    let db = active_database(state)?;
    let account = db
        .read(move |r| crate::storage::providers::get_provider(r, id))
        .await?;
    if account.is_some_and(|a| a.adapter.as_deref() == Some(vendor.as_str())) {
        Ok(SignInTarget::Existing(id))
    } else {
        Err(HaexError::InvalidInput {
            reason: format!("delegate.account_gone: {}", vendor.as_str()),
        })
    }
}

fn cancelled(vendor: DelegateVendor) -> HaexError {
    HaexError::InvalidInput {
        reason: format!("delegate.signin_cancelled: {}", vendor.as_str()),
    }
}

/// Stops the sign-in of `vendor` that is waiting for the person (the dialog was closed). Idempotent.
#[tauri::command]
pub async fn cancel_cli_delegate_connect(
    connect_state: State<'_, DelegateConnectState>,
    vendor: String,
) -> Result<()> {
    let Some(vendor) = DelegateVendor::parse(&vendor) else {
        return Ok(());
    };
    if vendor == DelegateVendor::Claude {
        // The session and its running slot change ownership under the same lock.
        let mut pending = connect_state.pending_claude.lock().await;
        if connect_state.cancel(vendor) {
            pending.take();
        }
    } else {
        connect_state.cancel(vendor);
    }
    Ok(())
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
    let vendor = DelegateVendor::Claude;
    let none = || HaexError::InvalidInput {
        reason: "no claude connect flow is currently awaiting a code".into(),
    };
    let mut guard = connect_state.pending_claude.lock().await;
    let mut session = guard.take().ok_or_else(none)?;
    let (sign_in, cancel) = connect_state.submission(vendor).ok_or_else(none)?;
    drop(guard);

    let submitted = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(cancelled(vendor)),
        result = gate.run(submit_claude_code(&mut session, &args.code)) => result,
    };
    if submitted.is_err() {
        connect_state.finish(vendor, sign_in);
    }
    let token = match submitted? {
        Ok(token) => token,
        Err(error) => {
            // The flow ends with a failed submit: after a code that was not accepted the program
            // waits for Enter to start another sign-in, so this session cannot take the next
            // code. Dropping it stops the program; the user connects again for a new link.
            drop(session);
            connect_state.finish(vendor, sign_in);
            return Err(match error {
                crate::adapters::AdapterError::InvalidCredentials => HaexError::InvalidInput {
                    reason: format!("{CODE_REJECTED}: the sign-in code was not accepted"),
                },
                other => map_adapter_error(other),
            });
        }
    };
    // Only this sign-in may claim its target after the wait.
    let target = connect_state
        .begin_writing(vendor, sign_in)
        .ok_or_else(none)?;
    let persisted = upsert_delegate_provider(&app, &state, "claude", &target, token).await;
    connect_state.finish(vendor, sign_in);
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
            provider_id: Some(provider.id),
            vendor: "claude",
            status: "success",
            url: None,
            code: None,
            message: None,
        },
    );
    Ok(provider.into())
}
