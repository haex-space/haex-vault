//! The commands of the page "Data on this device" (spec 112; `contracts/local-data-commands.md`).

use tauri::{AppHandle, State};

use super::overview::{overview, LocalDataOverview};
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
