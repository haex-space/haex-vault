//! What an extension has running when the user is about to disable, update or remove it, and how
//! such a change is told to wait or to end (spec 110 FR-033, research R16): `extension_running_work`,
//! `extension_change_escalate` and the `running` choice of the three changing commands.

use serde::{Deserialize, Serialize};
use tauri::State;
use ts_rs::TS;
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::extensions::backend::gate::ChangeMode;
use crate::extensions::background::ActivityKind;
use crate::extensions::host::ExtensionHost;
use crate::state::AppState;
use crate::state_utils::active_database;

/// What the user chose when told that backend calls are running. Absent means `End`: callers that
/// ask nothing (sync, a second device) keep the behaviour they had.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum RunningChoice {
    /// Let the running calls finish, then change.
    Wait,
    /// Cancel the running calls now, then change.
    End,
}

/// The gate mode of the user's choice.
pub(crate) fn mode_of(choice: Option<RunningChoice>) -> ChangeMode {
    match choice {
        Some(RunningChoice::Wait) => ChangeMode::Wait,
        Some(RunningChoice::End) | None => ChangeMode::End,
    }
}

/// An item the change ends too, because it lives with the extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct KeptItem {
    #[ts(inline)]
    pub kind: ActivityKind,
    pub id: String,
}

/// What a change of one extension would stop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct RunningWork {
    /// Backend calls running now.
    pub invocations: u32,
    /// A running call waits for the user's answer to a dialog: waiting would wait for the user.
    pub user_waiting: bool,
    /// Background activity that ends with the change.
    #[ts(inline)]
    pub kept: Vec<KeptItem>,
}

/// Reads what `extension` has running. A dialog counts as a waiting call only while a call runs.
pub(crate) fn running_work(host: &ExtensionHost, extension: Uuid) -> RunningWork {
    let invocations = host.backend_gate.running(extension);
    RunningWork {
        invocations: u32::try_from(invocations).unwrap_or(u32::MAX),
        user_waiting: invocations > 0 && host.has_open_dialog(extension),
        kept: host
            .background_activity(extension)
            .into_iter()
            .map(|item| KeptItem {
                kind: item.kind,
                id: item.id,
            })
            .collect(),
    }
}

/// Ends the calls a waiting change is waiting for. Does nothing when no change waits.
pub(crate) fn escalate(host: &ExtensionHost, extension_id: &str, change_id: &str) -> Result<()> {
    let extension = Uuid::parse_str(extension_id).map_err(|_| HaexError::ExtensionNotFound)?;
    let change_id = Uuid::parse_str(change_id).map_err(|_| HaexError::ExtensionNotFound)?;
    host.backend_gate.escalate_for(extension, Some(change_id));
    Ok(())
}

/// What the extension has running, for the question before a disable, an update or a removal.
#[tauri::command]
pub async fn extension_running_work(
    state: State<'_, AppState>,
    extension_id: String,
) -> Result<RunningWork> {
    active_database(&state)?;
    let extension = Uuid::parse_str(&extension_id).map_err(|_| HaexError::ExtensionNotFound)?;
    Ok(running_work(&state.extensions(), extension))
}

/// "End now" while a change waits for the running calls.
#[tauri::command]
pub async fn extension_change_escalate(
    state: State<'_, AppState>,
    extension_id: String,
    change_id: String,
) -> Result<()> {
    active_database(&state)?;
    escalate(&state.extensions(), &extension_id, &change_id)
}

#[cfg(test)]
#[path = "running_work_tests.rs"]
mod running_work_tests;
