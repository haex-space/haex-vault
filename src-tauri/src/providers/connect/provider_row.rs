//! Writes the provider row of a connected delegate vendor: inserts a new one or updates the existing one.

use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::providers::{self as storage, Provider, ProviderCapability, ProviderKind};
use crate::vault_gate::VaultDb;
use tauri::{AppHandle, State};
use uuid::Uuid;

/// Inserts or, if a `cli_delegate` row already exists for `vendor`, updates
/// its credentials in place (upsert semantics, contracts/tauri-commands.md —
/// FR-014 reconnect is the same command pair, not a separate route). Refresh
/// failures are logged, not surfaced — matches `add_provider`'s existing
/// "insert always succeeds, refresh is best-effort" behavior.
pub(super) async fn upsert_delegate_provider(
    app: &AppHandle,
    state: &State<'_, AppState>,
    vendor: &str,
    name: String,
    credentials: Vec<u8>,
) -> Result<Provider> {
    let db = active_database(state)?;
    // The write is one of the two that make up a connection: a sign-out of the vendor waits for it.
    // The refresh below is not held, it re-reads the row and finds the credentials changed.
    let provider = {
        let _lifecycle = super::super::vendor_lock::hold(vendor).await;
        write_delegate_provider(&db, vendor, name, credentials).await?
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

/// Writes the `cli_delegate` row of `vendor`: a new one, or the credentials of the existing one.
/// The row names no program and no address: the tool is the vault's own installation (spec 094).
pub(in super::super) async fn write_delegate_provider(
    db: &VaultDb,
    vendor: &str,
    name: String,
    credentials: Vec<u8>,
) -> Result<Provider> {
    let vendor_owned = vendor.to_string();
    db.write(move |tx| {
        // A vendor whose credential is in the password manager has one row per vault: rows that
        // a sync of two devices left side by side are reduced to the one with the smallest id.
        let existing =
            if super::super::delegate_credential::lives_in_password_manager(&vendor_owned) {
                storage::reduce_cli_delegate_duplicates(tx, &vendor_owned)?
            } else {
                storage::find_cli_delegate_provider(tx, &vendor_owned)?
            };
        match existing {
            Some(id) => {
                let mut provider =
                    storage::get_provider(tx, id)?.ok_or_else(|| HaexError::CrdtInit {
                        reason: "cli_delegate provider vanished during reconnect".into(),
                    })?;
                provider.base_url = None;
                provider.credentials = Some(credentials);
                storage::update_provider(tx, &provider)?;
                Ok(Some(provider))
            }
            None => {
                let provider = Provider {
                    id: Uuid::new_v4(),
                    kind: ProviderKind::CliDelegate,
                    adapter: Some(vendor_owned.clone()),
                    name,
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
        }
    })
    .await?
    .ok_or_else(|| HaexError::CrdtInit {
        reason: "cli_delegate provider vanished immediately after being written".into(),
    })
}
