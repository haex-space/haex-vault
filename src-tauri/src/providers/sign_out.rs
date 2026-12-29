//! "Sign out" of a subscription provider (spec 121 FR-010): the connection goes, everything else
//! stays.
//!
//! What HaexVault stores of a sign-in is the provider row's `credentials` (a Claude token, a Codex
//! `auth.json`, an empty marker for Abacus AI) and, for Abacus AI, the entry of the password
//! manager (spec 096). The tools keep no sign-in of their own: every run gets a disposable
//! configuration folder (spec 094 FR-011), so nothing outside these two places is touched. The row,
//! its models and what names them (grants, default model, profile membership, favorites) stay; a
//! signed-out provider offers no model, like a switched-off one. Only removing the provider deletes
//! them (FR-019). A chat session that was loaded with the credentials is dropped with them.

use tauri::State;
use uuid::Uuid;

use super::connect::DelegateConnectState;
use super::{delegate_credential, vendor_lock};
use crate::chat::session::ChatState;
use crate::cli_tools::install::InstallError;
use crate::cli_tools::uses;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::providers::{self as storage, ProviderKind};
use crate::vault_gate::VaultDb;

/// Signs one account out: clears its credentials, keeps the row, its models and the program.
/// Refused while a request of the account runs or its sign-in is waiting for the person.
#[tauri::command]
pub async fn sign_out_cli_delegate(
    state: State<'_, AppState>,
    connect_state: State<'_, DelegateConnectState>,
    chat: State<'_, ChatState>,
    provider_id: Uuid,
) -> Result<()> {
    let db = active_database(&state)?;
    let busy = || uses::account_in_use(provider_id) || connect_state.is_connecting(provider_id);
    sign_out_in(&db, provider_id, busy).await?;
    // A session loaded before the sign-out holds its own copy of the credentials: it goes too, so
    // that the next send in a thread that used it must connect again.
    chat.clear_provider_session(provider_id);
    Ok(())
}

/// [`sign_out_cli_delegate`] on a vault at hand; `busy` says, once the vendor's lifecycle is held,
/// whether a request or a sign-in of the account is under way. An account that is signed out
/// already stays so.
///
/// The row goes first, then the entry of the password manager: the row is what the settings, the
/// model lists and the adapter read, so a sign-out that is interrupted between the two leaves the
/// account signed out with an entry that nothing reads and the next sign-in replaces.
pub(crate) async fn sign_out_in(db: &VaultDb, id: Uuid, busy: impl FnOnce() -> bool) -> Result<()> {
    let vendor = db
        .read(move |r| storage::get_provider(r, id))
        .await?
        .filter(|provider| provider.kind == ProviderKind::CliDelegate)
        .and_then(|provider| provider.adapter)
        .ok_or_else(|| HaexError::InvalidInput {
            reason: format!("provider {id} is no subscription account"),
        })?;
    // Held to the end: a sign-in that persists its connection waits for this sign-out, and the
    // check for a sign-in under way is made once nobody else is changing the connection.
    let _lifecycle = vendor_lock::hold(&vendor).await;
    if busy() {
        return Err(HaexError::InvalidInput {
            reason: InstallError::InUse.to_string(),
        });
    }
    // Asked while the row still has its marker.
    let legacy = delegate_credential::may_use_legacy(db, &vendor, id).await?;
    if delegate_credential::lives_in_password_manager(&vendor) {
        delegate_credential::delete_account(db, &vendor, id, legacy).await?;
    }
    // Keep the marker until password-manager deletion succeeds. A retry can then still identify
    // and remove an unscoped legacy credential after a transient deletion failure.
    db.write(move |tx| {
        storage::clear_credentials(tx, id)?;
        Ok(())
    })
    .await?;
    Ok(())
}
