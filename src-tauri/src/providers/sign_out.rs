//! "Sign out" of a subscription provider (spec 121 FR-010, FR-019): the connection goes and
//! everything that belongs to it, the provider row and its program stay.
//!
//! What HaexVault stores of a sign-in is the provider row's `credentials` (a Claude token, a Codex
//! `auth.json`, an empty marker for Abacus AI) and, for Abacus AI, the entry of the password
//! manager (spec 096). The tools keep no sign-in of their own: every run gets a disposable
//! configuration folder (spec 094 FR-011), so nothing outside these two places is touched. The row
//! keeps its id, but what belongs to the connection goes with it, exactly as when a provider is
//! deleted (FR-019, [`super::delete_cleanup`]): the cached models, the extensions' grants and
//! default model, the profile membership and the favorites. No list offers a model that cannot
//! run, and a reconnect starts clean and reads the models again. A chat session that was loaded
//! with the credentials is dropped with them.

use tauri::{AppHandle, State};
use uuid::Uuid;

use super::connect::DelegateConnectState;
use super::{delegate_credential, delete_cleanup, vendor_lock};
use crate::adapters::cli_delegate::DelegateVendor;
use crate::chat::session::ChatState;
use crate::cli_tools::install::InstallError;
use crate::cli_tools::uses;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::providers as storage;
use crate::vault_gate::VaultDb;

/// Signs `vendor` out: clears its credentials, its cached models and everything that names one of
/// them, keeps the row and the program.
/// Refused while a request of the vendor runs or its sign-in is waiting for the person.
#[tauri::command]
pub async fn sign_out_cli_delegate(
    app: AppHandle,
    state: State<'_, AppState>,
    connect_state: State<'_, DelegateConnectState>,
    chat: State<'_, ChatState>,
    vendor: String,
) -> Result<()> {
    let db = active_database(&state)?;
    let busy = || {
        let running = match crate::cli_tools::tools_of_open_vault(&app, &state) {
            Ok(tools) => uses::vendor_in_use(&tools.paths().cli_tool_dir(tools.vault(), &vendor)),
            // Without tools there is no program that could be running.
            Err(_) => false,
        };
        running || connect_state.is_connecting(&vendor)
    };
    let cleared = sign_out_in(&db, &vendor, busy).await?;
    // A session loaded before the sign-out holds its own copy of the credentials: it goes too, so
    // that the next send in a thread that used it must connect again.
    let mut session = chat.session.lock().map_err(|e| HaexError::CrdtInit {
        reason: format!("chat.session mutex poisoned: {e}"),
    })?;
    if session
        .as_ref()
        .and_then(|open| open.provider_id)
        .is_some_and(|id| cleared.contains(&id))
    {
        *session = None;
    }
    Ok(())
}

/// [`sign_out_cli_delegate`] on a vault at hand; `busy` says, once the vendor's lifecycle is held,
/// whether a request or a sign-in of `vendor` is under way. A vendor that is not connected is
/// already signed out. Returns the ids of the rows that were signed out.
///
/// The row goes first, then the entry of the password manager: the row is what the settings, the
/// model lists and the adapter read, so a sign-out that is interrupted between the two leaves the
/// vendor signed out with an entry that nothing reads and the next sign-in replaces.
pub(crate) async fn sign_out_in(
    db: &VaultDb,
    vendor: &str,
    busy: impl FnOnce() -> bool,
) -> Result<Vec<Uuid>> {
    if DelegateVendor::parse(vendor).is_none() {
        return Err(HaexError::InvalidInput {
            reason: format!("unknown delegate vendor: {vendor}"),
        });
    }
    // Held to the end: a sign-in that persists its connection waits for this sign-out, and the
    // check for a sign-in under way is made once nobody else is changing the connection.
    let _lifecycle = vendor_lock::hold(vendor).await;
    if busy() {
        return Err(HaexError::InvalidInput {
            reason: InstallError::InUse.to_string(),
        });
    }
    let vendor_owned = vendor.to_owned();
    let cleared = db
        .write(move |tx| {
            let ids = storage::cli_delegate_provider_ids(tx, &vendor_owned)?;
            for id in &ids {
                storage::clear_credentials(tx, *id)?;
                delete_cleanup::remove_models_and_references(tx, *id)?;
            }
            Ok(ids)
        })
        .await?;
    if delegate_credential::lives_in_password_manager(vendor) {
        delegate_credential::delete(db, vendor).await?;
    }
    Ok(cleared)
}
