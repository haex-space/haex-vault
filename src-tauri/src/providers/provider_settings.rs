//! What a person sets on any provider in its view (spec 121): whether it is on (FR-013) and the name
//! it is shown under (FR-014). Neither changes a credential, a model, a grant or a membership; the
//! provider's id stays, so everything keyed to it keeps working when it is switched on again.

use tauri::State;
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::providers as storage;
use crate::vault_gate::VaultDb;

/// The longest display name; a name is a label of one line.
pub(crate) const DISPLAY_NAME_MAX_CHARS: usize = 80;

/// Switches a provider on or off. A provider that is off is not offered to the chat, the model
/// picker, extension grants or agents, and is not refreshed or started.
#[tauri::command]
pub async fn set_provider_enabled(
    state: State<'_, AppState>,
    provider_id: Uuid,
    enabled: bool,
) -> Result<()> {
    let db = active_database(&state)?;
    set_enabled_in(&db, provider_id, enabled).await
}

/// [`set_provider_enabled`] on a vault at hand.
pub(crate) async fn set_enabled_in(db: &VaultDb, id: Uuid, enabled: bool) -> Result<()> {
    let changed = db
        .write(move |tx| storage::set_enabled(tx, id, enabled))
        .await?;
    found(changed, id)
}

/// Sets the name a provider is shown under; an empty name clears it, and the provider is shown
/// under the name it was given again.
#[tauri::command]
pub async fn set_provider_display_name(
    state: State<'_, AppState>,
    provider_id: Uuid,
    display_name: Option<String>,
) -> Result<()> {
    let db = active_database(&state)?;
    set_display_name_in(&db, provider_id, display_name).await
}

/// [`set_provider_display_name`] on a vault at hand.
pub(crate) async fn set_display_name_in(
    db: &VaultDb,
    id: Uuid,
    display_name: Option<String>,
) -> Result<()> {
    let name = display_name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    if let Some(name) = &name {
        if name.chars().count() > DISPLAY_NAME_MAX_CHARS {
            return Err(HaexError::InvalidInput {
                reason: format!("a display name has at most {DISPLAY_NAME_MAX_CHARS} characters"),
            });
        }
    }
    let changed = db
        .write(move |tx| storage::set_display_name(tx, id, name.as_deref()))
        .await?;
    found(changed, id)
}

fn found(changed: usize, id: Uuid) -> Result<()> {
    if changed == 0 {
        return Err(HaexError::InvalidInput {
            reason: format!("provider {id} not found"),
        });
    }
    Ok(())
}
