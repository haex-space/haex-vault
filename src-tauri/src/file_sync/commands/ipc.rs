//! The Tauri commands of sync rules, which resolve the open vault and this device and call the rule functions.

use super::super::manage::{self, SyncRulePlan};
use super::super::model::{SyncRule, SyncRuleDraft, SyncRuleSide};
use super::super::pending::{self, SyncRulePending, SyncRulePendingChoice};
use super::super::rules::SyncRuleError;
use super::super::run_log::{SyncRuleRun, SyncRuleRunItem};
use super::super::schedule::Command;
use super::super::service::{
    device_name, open_rule_place, FileSyncState, SyncRulesChanged, SYNC_RULES_CHANGED,
};
use super::super::status::{SyncRuleFileError, SyncRuleView};
use super::{
    create, delete, here, list, log_depth, pending_list, place_error, preview_rule, rule_of,
    run_items, runs, scan_error, set_enabled, set_log_depth, update, view,
};
use crate::files::state::FilesState;
use crate::passwords::clock;
use tauri::{AppHandle, Emitter, Manager};

pub(super) fn view_one(app: &AppHandle, rule: SyncRule) -> SyncRuleView {
    let session = app.state::<FileSyncState>().session();
    view(rule, 0, session.as_ref().map(|session| &*session.shared))
}

#[tauri::command]
pub async fn sync_rules_list(app: AppHandle) -> Result<Vec<SyncRuleView>, SyncRuleError> {
    let (db, device) = here(&app)?;
    let session = app.state::<FileSyncState>().session();
    list(
        &db,
        &device,
        session.as_ref().map(|session| &*session.shared),
    )
    .await
}

#[tauri::command]
pub async fn sync_rules_create(
    app: AppHandle,
    draft: SyncRuleDraft,
) -> Result<SyncRuleView, SyncRuleError> {
    let (db, device) = here(&app)?;
    let own = app.state::<FilesState>().own.clone();
    let rule = create(&db, &device, &own, draft).await?;
    app.state::<FileSyncState>().send(Command::Reload);
    Ok(view_one(&app, rule))
}

#[tauri::command]
pub async fn sync_rules_update(
    app: AppHandle,
    id: String,
    draft: SyncRuleDraft,
) -> Result<SyncRuleView, SyncRuleError> {
    let (db, device) = here(&app)?;
    let own = app.state::<FilesState>().own.clone();
    let sync = app.state::<FileSyncState>();
    sync.cancel_and_wait(id.clone()).await;
    let result = update(&db, &device, &own, &id, draft).await;
    sync.send(Command::Reload);
    sync.release_cancel(id);
    let rule = result?;
    Ok(view_one(&app, rule))
}

#[tauri::command]
pub async fn sync_rules_set_enabled(
    app: AppHandle,
    id: String,
    enabled: bool,
) -> Result<SyncRuleView, SyncRuleError> {
    let (db, device) = here(&app)?;
    let sync = app.state::<FileSyncState>();
    if !enabled {
        sync.cancel_and_wait(id.clone()).await;
    }
    let result = set_enabled(&db, &device, &id, enabled).await;
    sync.send(Command::Reload);
    if !enabled {
        sync.release_cancel(id.clone());
    }
    let rule = result?;
    Ok(view_one(&app, rule))
}

#[tauri::command]
pub async fn sync_rules_delete(app: AppHandle, id: String) -> Result<(), SyncRuleError> {
    let (db, device) = here(&app)?;
    let sync = app.state::<FileSyncState>();
    sync.cancel_and_wait(id.clone()).await;
    let result = delete(&db, &device, &id).await;
    sync.send(Command::Reload);
    sync.release_cancel(id);
    result?;
    Ok(())
}

#[tauri::command]
pub async fn sync_rules_run_now(app: AppHandle, id: String) -> Result<(), SyncRuleError> {
    let (db, device) = here(&app)?;
    rule_of(&db, &device, &id).await?;
    app.state::<FileSyncState>().send(Command::Run(id));
    Ok(())
}

#[tauri::command]
pub async fn sync_rules_cancel(app: AppHandle, id: String) -> Result<(), SyncRuleError> {
    let sync = app.state::<FileSyncState>();
    sync.cancel_and_wait(id.clone()).await;
    sync.release_cancel(id);
    Ok(())
}

#[tauri::command]
pub async fn sync_rules_pending_list(
    app: AppHandle,
    id: String,
) -> Result<Vec<SyncRulePending>, SyncRuleError> {
    let (db, device) = here(&app)?;
    pending_list(&db, &device, &id).await
}

/// Applies the user's choice at once; a run of the rule stops meanwhile and goes on after. Returns
/// the files whose step failed; they stay in the list.
#[tauri::command]
pub async fn sync_rules_pending_resolve(
    app: AppHandle,
    id: String,
    paths: Vec<String>,
    choice: SyncRulePendingChoice,
) -> Result<Vec<SyncRuleFileError>, SyncRuleError> {
    let (db, device) = here(&app)?;
    let rule = rule_of(&db, &device, &id).await?;
    let sync = app.state::<FileSyncState>();
    let was_running = sync.session().is_some_and(|session| {
        session
            .shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
            .contains(&id)
    });
    sync.cancel_and_wait(id.clone()).await;
    let result = async {
        let source = open_rule_place(&app, &rule, SyncRuleSide::Source)
            .await
            .map_err(place_error)?;
        let target = open_rule_place(&app, &rule, SyncRuleSide::Target)
            .await
            .map_err(place_error)?;
        let run_id = uuid::Uuid::new_v4().to_string();
        pending::resolve(
            &db,
            &device,
            &rule,
            &run_id,
            source.as_ref(),
            target.as_ref(),
            &paths,
            choice,
        )
        .await
        .map_err(place_error)
    }
    .await;
    sync.release_cancel(id.clone());
    if was_running {
        sync.send(Command::Run(id.clone()));
    }
    if let Err(error) = app.emit(SYNC_RULES_CHANGED, SyncRulesChanged { rule_id: Some(id) }) {
        log::warn!("file_sync: emit {SYNC_RULES_CHANGED} failed: {error}");
    }
    Ok(result?
        .failures
        .into_iter()
        .map(|(path, reason)| SyncRuleFileError { path, reason })
        .collect())
}

#[tauri::command]
pub async fn sync_rules_runs(
    app: AppHandle,
    id: String,
) -> Result<Vec<SyncRuleRun>, SyncRuleError> {
    let (db, device) = here(&app)?;
    runs(&db, &device, &id).await
}

#[tauri::command]
pub async fn sync_rules_run_items(
    app: AppHandle,
    run_id: String,
    offset: u32,
    limit: u32,
) -> Result<Vec<SyncRuleRunItem>, SyncRuleError> {
    let (db, device) = here(&app)?;
    run_items(&db, &device, &run_id, offset, limit).await
}

#[tauri::command]
pub async fn sync_rules_log_depth_get(app: AppHandle) -> Result<u32, SyncRuleError> {
    let (db, device) = here(&app)?;
    log_depth(&db, &device).await
}

#[tauri::command]
pub async fn sync_rules_log_depth_set(app: AppHandle, depth: u32) -> Result<(), SyncRuleError> {
    let (db, device) = here(&app)?;
    set_log_depth(&db, &device, depth).await
}

/// What a run would do now; changes nothing. `id` alone previews a stored rule, `draft` a new one,
/// both a change of a stored one.
#[tauri::command]
pub async fn sync_rules_preview(
    app: AppHandle,
    id: Option<String>,
    draft: Option<SyncRuleDraft>,
) -> Result<SyncRulePlan, SyncRuleError> {
    let (db, device) = here(&app)?;
    let own = app.state::<FilesState>().own.clone();
    let (rule, state) = preview_rule(&db, &device, &own, id.as_deref(), draft).await?;
    let source = open_rule_place(&app, &rule, SyncRuleSide::Source)
        .await
        .map_err(place_error)?;
    let target = open_rule_place(&app, &rule, SyncRuleSide::Target)
        .await
        .map_err(place_error)?;
    let name = device_name(&db, &device).await;
    let today: String = clock::now().chars().take(10).collect();
    manage::preview(
        &rule,
        source.as_ref(),
        target.as_ref(),
        &state,
        &name,
        &today,
    )
    .await
    .map_err(scan_error)
}
