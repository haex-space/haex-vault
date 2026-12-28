//! Writes the provider row of a connected account: a new one, or the credentials of the given one.

use super::SignInTarget;
use crate::error::{HaexError, Result};
use crate::providers::account_names::free_account_name;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::providers::{self as storage, Provider, ProviderCapability, ProviderKind};
use crate::vault_gate::VaultDb;
use tauri::{AppHandle, State};
use uuid::Uuid;

/// Writes the account `target` of `vendor` with `credentials`. Refresh failures are logged, not
/// surfaced — matches `add_provider`'s existing "insert always succeeds, refresh is best-effort"
/// behavior.
pub(super) async fn upsert_delegate_provider(
    app: &AppHandle,
    state: &State<'_, AppState>,
    vendor: &str,
    target: &SignInTarget,
    credentials: Vec<u8>,
) -> Result<Provider> {
    let db = active_database(state)?;
    // The write is one of the two that make up a connection: a sign-out of the vendor waits for it.
    // The refresh below is not held, it re-reads the row and finds the credentials changed.
    let provider = {
        let _lifecycle = super::super::vendor_lock::hold(vendor).await;
        write_delegate_provider(&db, vendor, target, credentials).await?
    };

    // Fixed text only: the error may carry what the tool printed. A provider that is switched off
    // keeps the new sign-in but is not contacted (spec 121 FR-013).
    let tools = crate::cli_tools::tools_of_open_vault(app, state).ok();
    if provider.enabled
        && super::super::do_refresh_with(&db, &provider, tools, state.gate().children())
            .await
            .is_err()
    {
        log::warn!("cli_delegate model refresh after connect failed");
    }

    Ok(provider)
}

/// Writes the `cli_delegate` row of `target`: a new account, or the credentials of an existing one.
/// The row names no program and no address: the tool is the vault's own installation (spec 094).
pub(in super::super) async fn write_delegate_provider(
    db: &VaultDb,
    vendor: &str,
    target: &SignInTarget,
    credentials: Vec<u8>,
) -> Result<Provider> {
    let vendor_owned = vendor.to_string();
    let target = target.clone();
    db.write(move |tx| match target {
        SignInTarget::Existing(id) => {
            let Some(mut provider) = storage::get_provider(tx, id)?.filter(|provider| {
                provider.kind == ProviderKind::CliDelegate
                    && provider.adapter.as_deref() == Some(vendor_owned.as_str())
            }) else {
                return Ok(None);
            };
            provider.base_url = None;
            provider.credentials = Some(credentials);
            storage::update_provider(tx, &provider)?;
            Ok(Some(provider))
        }
        SignInTarget::New { name } => {
            let taken = storage::list_providers(tx)?
                .into_iter()
                .filter(|p| p.adapter.as_deref() == Some(vendor_owned.as_str()))
                .map(|p| p.name)
                .collect();
            let provider = Provider {
                id: Uuid::new_v4(),
                kind: ProviderKind::CliDelegate,
                adapter: Some(vendor_owned.clone()),
                name: free_account_name(&name, &taken),
                // The tool is the vault's own installation (spec 094): no binary name.
                base_url: None,
                credentials: Some(credentials),
                created_at: super::super::now_ms(),
                capability: ProviderCapability::Chat,
                enabled: true,
                display_name: None,
            };
            storage::insert_provider(tx, &provider)?;
            Ok(Some(provider))
        }
    })
    .await?
    // Removed while its sign-in ran: the sign-in fails and creates nothing.
    .ok_or_else(|| HaexError::InvalidInput {
        reason: format!("delegate.account_gone: {vendor}"),
    })
}
