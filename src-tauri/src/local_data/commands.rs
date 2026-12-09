//! The commands of the page "Data on this device" (spec 112; `contracts/local-data-commands.md`).

use std::sync::Arc;

use tauri::{AppHandle, Emitter, State};

use super::clear::{authorize, clear_kind, ClearEnv};
use super::folders::Roots;
use super::overview::{overview, LocalDataOverview};
use super::owner::{owner_of, Owner};
use super::report::LocalDataReport;
use crate::chat::local_model::{chosen_local_model, deactivate};
use crate::chat::session::ChatState;
use crate::error::{HaexError, Result};
use crate::extensions::commands::emit_changed;
use crate::extensions::dev_clear::DevExtensionsOwner;
use crate::models::clear::ModelsOwner;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::wm_session_commands::current_device_uuid;
use crate::vault_gate::VaultDb;

/// Every kind of device-local data with its size and class, and the total. Read only; the sizes are
/// current at the call.
#[tauri::command]
pub async fn local_data_list(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LocalDataOverview> {
    let db = active_database(&state)?;
    let vault = state.active_name()?.ok_or(HaexError::NoActiveInstance)?;
    overview(&app, &db, &vault).await
}

/// The event a deletion announces, so an open page reads the sizes again. The payload is the report.
pub const CHANGED_EVENT: &str = "local-data://changed";

/// The owners that need the running app (the extension host, the chat); every other kind's owner
/// comes from [`owner_of`].
async fn owner_with_app(
    app: &AppHandle,
    state: &State<'_, AppState>,
    chat: &State<'_, ChatState>,
    db: &VaultDb,
    kind_id: &str,
) -> Result<Option<Box<dyn Owner>>> {
    match kind_id {
        "dev-extensions" => {
            let handle = app.clone();
            Ok(Some(Box::new(DevExtensionsOwner::new(
                db.clone(),
                state.extensions(),
                current_device_uuid(app, db)?,
                Arc::new(move |ids| emit_changed(&handle, ids)),
            ))))
        }
        "models" => {
            let owner = ModelsOwner::new(app.clone());
            if let Some(reason) = owner.busy() {
                return Err(HaexError::LocalDataBusy {
                    kind_id: kind_id.to_owned(),
                    reason,
                });
            }
            // The chosen model must not point at a file that is gone, as when one model is deleted.
            if chosen_local_model(state).await?.is_some() {
                deactivate(state, chat).await?;
            }
            Ok(Some(Box::new(owner)))
        }
        _ => Ok(None),
    }
}

/// Deletes one clearable kind for good and says what it freed. The first thing it does is look the id
/// up in the registry: a protected or unknown id is refused before any code of a deletion runs. It
/// never waits: a kind that is in use is refused with the reason (spec 112 R5, R7).
#[tauri::command]
pub async fn local_data_clear(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: State<'_, ChatState>,
    kind_id: String,
) -> Result<LocalDataReport> {
    let target = authorize(&kind_id)?;
    let db = active_database(&state)?;
    let vault = state.active_name()?.ok_or(HaexError::NoActiveInstance)?;
    let roots = Roots::from_app(&app, Some(&vault))?;
    let special = owner_with_app(&app, &state, &chat, &db, target.kind.as_str()).await?;
    let report = tauri::async_runtime::spawn_blocking(move || {
        let owner: Option<&dyn Owner> = match &special {
            Some(owner) => Some(owner.as_ref()),
            None => owner_of(target.kind.as_str()),
        };
        clear_kind(&ClearEnv::standard(&db, &roots), &target, owner)
    })
    .await
    .map_err(|error| HaexError::PathResolution {
        reason: format!("local data deletion join: {error}"),
    })??;
    if let Err(error) = app.emit(CHANGED_EVENT, &report) {
        log::warn!("local data: could not announce the deletion: {error}");
    }
    Ok(report)
}
