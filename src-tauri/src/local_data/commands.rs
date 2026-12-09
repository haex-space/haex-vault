//! The commands of the page "Data on this device" (spec 112; `contracts/local-data-commands.md`).

use tauri::{AppHandle, Emitter, State};

use super::clear::{authorize, clear_kind, ClearEnv};
use super::folders::Roots;
use super::overview::{overview, LocalDataOverview};
use super::owner::owner_of;
use super::report::LocalDataReport;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;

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

/// Deletes one clearable kind for good and says what it freed. The first thing it does is look the id
/// up in the registry: a protected or unknown id is refused before any code of a deletion runs. It
/// never waits: a kind that is in use is refused with the reason (spec 112 R5, R7).
#[tauri::command]
pub async fn local_data_clear(
    app: AppHandle,
    state: State<'_, AppState>,
    kind_id: String,
) -> Result<LocalDataReport> {
    let target = authorize(&kind_id)?;
    let db = active_database(&state)?;
    let vault = state.active_name()?.ok_or(HaexError::NoActiveInstance)?;
    let roots = Roots::from_app(&app, Some(&vault))?;
    let report = tauri::async_runtime::spawn_blocking(move || {
        let owner = owner_of(target.kind.as_str());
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
