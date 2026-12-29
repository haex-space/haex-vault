//! The Abacus branch of the connect command: the device sign-in, and the short code a failed sign-in reports.

use super::{
    delegate_runtime, emit_progress, ConnectCliDelegateArgs, ConnectCliDelegateResult,
    DelegateConnectProgress, DelegateConnectState, SignInTarget,
};
use crate::adapters::cli_delegate::DelegateVendor;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::vault_gate::VaultGate;
use tauri::{AppHandle, State};

/// The Abacus branch of [`connect_cli_delegate`]: the device sign-in, run to its end (spec 096).
pub(super) async fn connect_abacus_command(
    app: &AppHandle,
    state: &State<'_, AppState>,
    gate: &State<'_, VaultGate>,
    connect_state: &State<'_, DelegateConnectState>,
    target: SignInTarget,
    args: ConnectCliDelegateArgs,
) -> Result<ConnectCliDelegateResult> {
    let email = args
        .email
        .as_deref()
        .map(str::trim)
        .filter(|email| !email.is_empty())
        .ok_or_else(|| HaexError::InvalidInput {
            reason: "abacusai needs the e-mail address of the account".into(),
        })?;
    let email = super::super::abacus_signin::Secret::new(email.to_owned());
    // The tool must be in this vault first: without it the flow ends here with the install action
    // (spec 094 FR-004), before any request goes out.
    let runtime = delegate_runtime(app, state, "abacusai")?;
    let db = active_database(state)?;
    // An e2e run points the sign-in at a server on this device (debug builds only).
    let client = match super::super::abacus_stand_in::active() {
        Some(base) => super::super::abacus_signin::Client::with_base(&base),
        None => super::super::abacus_signin::Client::new(),
    }
    .map_err(|e| super::super::connect_abacus::failure(&e))?;
    let slot = connect_state.begin(DelegateVendor::Abacus, target.clone())?;
    let cancel = slot.cancel.clone();
    let app_for_prompt = app.clone();
    let result = gate
        .run(super::super::connect_abacus::connect(
            &client,
            &db,
            &runtime.record,
            &target,
            &email,
            &cancel,
            |prompt| {
                emit_progress(
                    &app_for_prompt,
                    DelegateConnectProgress {
                        provider_id: args.provider_id,
                        vendor: "abacusai",
                        status: "awaiting_browser",
                        url: Some(prompt.uri.clone()),
                        code: Some(prompt.code.expose().to_owned()),
                        message: None,
                    },
                );
            },
        ))
        .await;
    drop(slot);
    let provider = match result {
        Ok(Ok(provider)) => provider,
        Ok(Err(error)) => {
            emit_progress(
                app,
                DelegateConnectProgress {
                    provider_id: args.provider_id,
                    vendor: "abacusai",
                    status: "error",
                    url: None,
                    code: None,
                    message: connect_failure_code(&error),
                },
            );
            return Err(error);
        }
        Err(error) => return Err(error),
    };
    // Best effort, as for the other vendors: the model list is the account's default. A provider
    // that is switched off keeps the new sign-in but is not contacted (spec 121 FR-013).
    let tools = crate::cli_tools::tools_of_open_vault(app, state).ok();
    if provider.enabled
        && super::super::do_refresh_with(&db, &provider, tools, gate.children())
            .await
            .is_err()
    {
        log::warn!("cli_delegate model refresh after connect failed");
    }
    emit_progress(
        app,
        DelegateConnectProgress {
            provider_id: Some(provider.id),
            vendor: "abacusai",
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

/// The short code the progress event of a failed sign-in carries: what the dialog words.
pub(super) fn connect_failure_code(error: &HaexError) -> Option<String> {
    let HaexError::InvalidInput { reason } = error else {
        return None;
    };
    let code = reason.strip_prefix("delegate.")?.split(':').next()?;
    Some(code.to_owned())
}
