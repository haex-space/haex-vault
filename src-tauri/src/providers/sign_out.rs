//! "Sign out" of a subscription provider (spec 121 FR-010): the connection goes, the provider and
//! its program stay.
//!
//! What HaexVault stores of a sign-in is the provider row's `credentials` (a Claude token, a Codex
//! `auth.json`, an empty marker for Abacus AI) and, for Abacus AI, the entry of the password
//! manager (spec 096). The tools keep no sign-in of their own: every run gets a disposable
//! configuration folder (spec 094 FR-011), so nothing outside these two places is touched. The row
//! keeps its id, so profile membership, grants and preferences stay with it; its cached models go,
//! so no list offers a model that cannot run, and the next connect reads them again.

use tauri::{AppHandle, State};

use super::connect::DelegateConnectState;
use super::delegate_credential;
use crate::adapters::cli_delegate::DelegateVendor;
use crate::cli_tools::install::InstallError;
use crate::cli_tools::uses;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::models as models_store;
use crate::storage::providers as storage;
use crate::vault_gate::VaultDb;

/// Signs `vendor` out: clears its credentials and cached models, keeps the row and the program.
/// Refused while a request of the vendor runs or its sign-in is waiting for the person.
#[tauri::command]
pub async fn sign_out_cli_delegate(
    app: AppHandle,
    state: State<'_, AppState>,
    connect_state: State<'_, DelegateConnectState>,
    vendor: String,
) -> Result<()> {
    let db = active_database(&state)?;
    let running = match crate::cli_tools::tools_of_open_vault(&app, &state) {
        Ok(tools) => uses::vendor_in_use(&tools.paths().cli_tool_dir(tools.vault(), &vendor)),
        // Without tools there is no program that could be running.
        Err(_) => false,
    };
    let busy = running || connect_state.is_connecting(&vendor);
    sign_out_in(&db, &vendor, busy).await
}

/// [`sign_out_cli_delegate`] on a vault at hand; `busy` says a request or a sign-in of `vendor` is
/// under way. A vendor that is not connected is already signed out.
pub(crate) async fn sign_out_in(db: &VaultDb, vendor: &str, busy: bool) -> Result<()> {
    if DelegateVendor::parse(vendor).is_none() {
        return Err(HaexError::InvalidInput {
            reason: format!("unknown delegate vendor: {vendor}"),
        });
    }
    if busy {
        return Err(HaexError::InvalidInput {
            reason: InstallError::InUse.to_string(),
        });
    }
    // The entry of the password manager first: if it fails the row still says "connected", and a
    // second attempt finishes the job.
    if delegate_credential::lives_in_password_manager(vendor) {
        delegate_credential::delete(db, vendor).await?;
    }
    let vendor = vendor.to_owned();
    db.write(move |tx| {
        for id in storage::cli_delegate_provider_ids(tx, &vendor)? {
            storage::clear_credentials(tx, id)?;
            models_store::replace_provider_models(tx, id, &[])?;
        }
        Ok(())
    })
    .await?;
    Ok(())
}
