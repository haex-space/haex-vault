//! The commands of the page "Data on this device" (spec 112; `contracts/local-data-commands.md`).

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Runtime, State};

use super::barrier;
use super::clear::{authorize_at_risk, clear_kind, clear_kind_held, ClearEnv, Clearable};
use super::clear_all::{clear_all, kinds_to_clear};
use super::folders::Roots;
use super::overview::{overview, LocalDataOverview};
use super::owner::{owner_of, Owner};
use super::report::LocalDataReport;
use crate::chat::local_model::{chosen_local_model, deactivate};
use crate::chat::session::ChatState;
use crate::error::{HaexError, Result};
use crate::extensions::commands::emit_changed;
use crate::extensions::dev_clear::DevExtensionsOwner;
use crate::extensions::registry::lifecycle::end_running;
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
async fn owner_with_app<R: Runtime>(
    app: &AppHandle<R>,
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

/// Deletes one kind that [`authorize`] let through, then tells an open page. Shared by the deletion of one
/// kind and of everything.
async fn clear_one<R: Runtime>(
    app: &AppHandle<R>,
    state: &State<'_, AppState>,
    chat: &State<'_, ChatState>,
    db: &VaultDb,
    roots: &Roots,
    target: Clearable,
) -> Result<LocalDataReport> {
    let special = owner_with_app(app, state, chat, db, target.kind.as_str()).await?;
    let extension = target.kind.extension_id();
    let host = state.extensions();
    let db = db.clone();
    let roots = roots.clone();
    let report = tauri::async_runtime::spawn_blocking(move || {
        let owner: Option<&dyn Owner> = match &special {
            Some(owner) => Some(owner.as_ref()),
            None => owner_of(target.kind.as_str()),
        };
        let env = ClearEnv::standard(&db, &roots);
        match extension {
            // An extension's data goes while its backend calls are drained and none starts, and
            // after what it runs in this process ended; it starts again with what is left (R6).
            // The kind is reserved first, so a second deletion of it is refused as busy at once
            // instead of waiting for the drain and then deleting again.
            Some(id) => {
                let barrier = barrier::begin(&target.kind)?;
                host.backend_change(id, || {
                    end_running(&host, id);
                    clear_kind_held(&env, &target, owner, &barrier)
                })
            }
            None => clear_kind(&env, &target, owner),
        }
    })
    .await
    .map_err(|error| HaexError::PathResolution {
        reason: format!("local data deletion join: {error}"),
    })??;
    if let Err(error) = app.emit(CHANGED_EVENT, &report) {
        log::warn!("local data: could not announce the deletion: {error}");
    }
    if let Some(id) = extension {
        emit_changed(app, vec![id.to_string()]);
    }
    Ok(report)
}

/// Deletes one clearable kind for good and says what it freed. The first thing it does is look the id
/// up in the registry: a protected or unknown id is refused before any code of a deletion runs, and so
/// is an at-own-risk kind unless `acknowledge_risk` says the person ticked its warning (FR-015). It
/// never waits: a kind that is in use is refused with the reason (spec 112 R5, R7).
#[tauri::command]
pub async fn local_data_clear(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: State<'_, ChatState>,
    kind_id: String,
    acknowledge_risk: bool,
) -> Result<LocalDataReport> {
    let target = authorize_at_risk(&kind_id, acknowledge_risk)?;
    let db = active_database(&state)?;
    let vault = state.active_name()?.ok_or(HaexError::NoActiveInstance)?;
    let roots = Roots::from_app(&app, Some(&vault))?;
    clear_one(&app, &state, &chat, &db, &roots, target).await
}

/// Deletes every kind the confirmation named, one after the other, and gives one report per kind in the
/// order of the registry. Only the confirmed ids are deleted, and only when they are clearable; kinds
/// that are shared with other vaults only when `include_shared` says so; protected and at-own-risk
/// kinds never. A kind in use is reported in `left` and the others still go (spec 112 US4).
#[tauri::command]
pub async fn local_data_clear_all<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    chat: State<'_, ChatState>,
    kind_ids: Vec<String>,
    include_shared: bool,
) -> Result<Vec<LocalDataReport>> {
    let db = active_database(&state)?;
    let vault = state.active_name()?.ok_or(HaexError::NoActiveInstance)?;
    let roots = Roots::from_app(&app, Some(&vault))?;
    let targets = kinds_to_clear(&kind_ids, include_shared);
    Ok(clear_all(targets, |target| {
        clear_one(&app, &state, &chat, &db, &roots, target)
    })
    .await)
}
