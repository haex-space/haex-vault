//! What a call of an extension's backend may use on this device, as the settings show and change it
//! (spec 129, contracts/backend-limits-commands.md). Only haex-vault's own window calls these.

use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::extensions::backend::effective::device_total_ram;
use crate::extensions::registry::backend_limits::{
    self, BackendLimitField, BackendLimitsView, BackendOwnValues,
};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::wm_session_commands::current_device_uuid;
use crate::vault_gate::VaultDb;

/// Runs `f` for an extension and this device off the async runtime.
async fn on_this_device<R: Send + 'static>(
    app: &AppHandle,
    state: &State<'_, AppState>,
    extension_id: &str,
    f: impl FnOnce(&VaultDb, Uuid, Uuid) -> Result<R> + Send + 'static,
) -> Result<R> {
    let id = Uuid::parse_str(extension_id).map_err(|_| HaexError::ExtensionNotFound)?;
    let db = active_database(state)?;
    let device = current_device_uuid(app, &db)?;
    tauri::async_runtime::spawn_blocking(move || f(&db, id, device))
        .await
        .map_err(|e| HaexError::InvalidInput {
            reason: format!("extension task: {e}"),
        })?
}

#[tauri::command]
pub async fn extension_backend_limits_get(
    app: AppHandle,
    state: State<'_, AppState>,
    extension_id: String,
) -> Result<BackendLimitsView> {
    on_this_device(&app, &state, &extension_id, |db, id, device| {
        backend_limits::view(db, id, device, device_total_ram())
    })
    .await
}

/// Sets the given values for this device; calls that run keep their bounds.
#[tauri::command]
pub async fn extension_backend_limits_set(
    app: AppHandle,
    state: State<'_, AppState>,
    extension_id: String,
    values: BackendOwnValues,
) -> Result<()> {
    on_this_device(&app, &state, &extension_id, move |db, id, device| {
        backend_limits::set(db, id, device, values.into(), device_total_ram())
    })
    .await
}

/// Drops this device's own value; without `field`, both.
#[tauri::command]
pub async fn extension_backend_limits_reset(
    app: AppHandle,
    state: State<'_, AppState>,
    extension_id: String,
    field: Option<BackendLimitField>,
) -> Result<()> {
    on_this_device(&app, &state, &extension_id, move |db, id, device| {
        backend_limits::reset(db, id, device, field)
    })
    .await
}
