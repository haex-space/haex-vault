//! Tauri commands of sync rules (contracts/tauri-commands.md): list, create, change, pause,
//! delete, run now, stop, the preview, the exclusion file, the deletions waiting for the user, and
//! the run log with its depth. The logic lives in the functions without Tauri below them; the
//! commands only find the vault, the device and the session.

use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use super::model::{SyncRule, SyncRuleDraft, SyncRuleOutcome};
use super::pending::{self, SyncRulePending};
use super::rules::{validate, SyncRuleError, SyncRuleErrorCode};
use super::run_log::{self, SyncRuleRun, SyncRuleRunItem, MAX_LOG_DEPTH};
use super::scan::ScanError;
use super::schedule::Shared;
use super::service::FileSyncState;
use super::status::{status_of, SyncRuleView};
use super::store;
use crate::files::local::OwnPlaces;
use crate::files::{FilesError, FilesErrorCode};
use crate::locks::lock_or_recover;
use crate::passwords::clock;
use crate::state::AppState;
use crate::vault_gate::VaultDb;

mod ignore;
mod ipc;

pub use ignore::{
    __cmd__sync_rules_ignore_get, __cmd__sync_rules_ignore_set,
    __tauri_command_name_sync_rules_ignore_get, __tauri_command_name_sync_rules_ignore_set,
    sync_rules_ignore_get, sync_rules_ignore_set,
};
pub use ipc::{
    __cmd__sync_rules_cancel, __cmd__sync_rules_create, __cmd__sync_rules_delete,
    __cmd__sync_rules_list, __cmd__sync_rules_log_depth_get, __cmd__sync_rules_log_depth_set,
    __cmd__sync_rules_pending_list, __cmd__sync_rules_pending_resolve, __cmd__sync_rules_preview,
    __cmd__sync_rules_run_items, __cmd__sync_rules_run_now, __cmd__sync_rules_runs,
    __cmd__sync_rules_set_enabled, __cmd__sync_rules_update,
    __tauri_command_name_sync_rules_cancel, __tauri_command_name_sync_rules_create,
    __tauri_command_name_sync_rules_delete, __tauri_command_name_sync_rules_list,
    __tauri_command_name_sync_rules_log_depth_get, __tauri_command_name_sync_rules_log_depth_set,
    __tauri_command_name_sync_rules_pending_list, __tauri_command_name_sync_rules_pending_resolve,
    __tauri_command_name_sync_rules_preview, __tauri_command_name_sync_rules_run_items,
    __tauri_command_name_sync_rules_run_now, __tauri_command_name_sync_rules_runs,
    __tauri_command_name_sync_rules_set_enabled, __tauri_command_name_sync_rules_update,
    sync_rules_cancel, sync_rules_create, sync_rules_delete, sync_rules_list,
    sync_rules_log_depth_get, sync_rules_log_depth_set, sync_rules_pending_list,
    sync_rules_pending_resolve, sync_rules_preview, sync_rules_run_items, sync_rules_run_now,
    sync_rules_runs, sync_rules_set_enabled, sync_rules_update,
};

fn unavailable(error: impl std::fmt::Display) -> SyncRuleError {
    log::warn!("file_sync: the vault could not be used: {error}");
    SyncRuleError::new(
        SyncRuleErrorCode::Unavailable,
        "the vault cannot be used now",
    )
}

pub(super) fn not_found() -> SyncRuleError {
    SyncRuleError::new(SyncRuleErrorCode::NotFound, "no such rule")
}

/// The rule `id` of `device`.
pub(super) async fn rule_of(
    db: &VaultDb,
    device: &str,
    id: &str,
) -> Result<SyncRule, SyncRuleError> {
    let (device, id) = (device.to_owned(), id.to_owned());
    db.read(move |r| Ok(store::rule(r, &device, &id)))
        .await
        .map_err(unavailable)?
        .map_err(unavailable)?
        .ok_or_else(not_found)
}

/// The rules of `device`, each with its status.
pub async fn list(
    db: &VaultDb,
    device: &str,
    shared: Option<&Mutex<Shared>>,
) -> Result<Vec<SyncRuleView>, SyncRuleError> {
    let owned = device.to_owned();
    let rows = db
        .read(move |r| {
            let rules = store::rules(r, &owned)?;
            let mut out = Vec::new();
            for rule in rules {
                let pending = store::pending(r, &owned, &rule.id)?.len();
                out.push((rule, pending));
            }
            Ok(out)
        })
        .await
        .map_err(unavailable)?;
    Ok(rows
        .into_iter()
        .map(|(rule, pending)| view(rule, pending, shared))
        .collect())
}

pub(super) fn view(rule: SyncRule, pending: usize, shared: Option<&Mutex<Shared>>) -> SyncRuleView {
    let guard = shared.map(|shared| lock_or_recover(&shared));
    let running = guard
        .as_ref()
        .is_some_and(|shared| shared.running.contains(&rule.id));
    let last = guard.as_ref().and_then(|shared| shared.last.get(&rule.id));
    let status = status_of(
        &rule,
        running,
        last,
        u32::try_from(pending).unwrap_or(u32::MAX),
    );
    SyncRuleView { rule, status }
}

pub(super) async fn others(
    db: &VaultDb,
    device: &str,
    except: Option<&str>,
) -> Result<Vec<SyncRule>, SyncRuleError> {
    let owned = device.to_owned();
    let mut rules = db
        .read(move |r| Ok(store::rules(r, &owned)))
        .await
        .map_err(unavailable)?
        .map_err(unavailable)?;
    rules.retain(|rule| Some(rule.id.as_str()) != except);
    Ok(rules)
}

/// Creates a rule of `device`.
pub async fn create(
    db: &VaultDb,
    device: &str,
    own: &OwnPlaces,
    draft: SyncRuleDraft,
) -> Result<SyncRule, SyncRuleError> {
    let draft = validate(
        resolve_kind(draft, None),
        &others(db, device, None).await?,
        own,
    )?;
    let id = uuid::Uuid::new_v4().to_string();
    let (owned, rule_id, now) = (device.to_owned(), id.clone(), clock::now());
    db.write(move |tx| {
        store::insert_rule(tx, &owned, &rule_id, &draft, &now)?;
        Ok(())
    })
    .await
    .map_err(unavailable)?;
    rule_of(db, device, &id).await
}

/// The draft with the kind of its source settled (spec 074 research R2): the one it names, else the kind of
/// the rule it changes, else a folder. A change that leaves the kind out, as an agent's may, keeps it.
pub fn resolve_kind(draft: SyncRuleDraft, stored: Option<&SyncRule>) -> SyncRuleDraft {
    let kind = draft
        .source_kind
        .or(stored.map(|rule| rule.source_kind))
        .unwrap_or_default();
    SyncRuleDraft {
        source_kind: Some(kind),
        ..draft
    }
}

/// Changes a rule of `device`; a change of places or direction starts it over (data-model.md).
pub async fn update(
    db: &VaultDb,
    device: &str,
    own: &OwnPlaces,
    id: &str,
    draft: SyncRuleDraft,
) -> Result<SyncRule, SyncRuleError> {
    let stored = rule_of(db, device, id).await?;
    let draft = validate(
        resolve_kind(draft, Some(&stored)),
        &others(db, device, Some(id)).await?,
        own,
    )?;
    let (owned, rule_id, now) = (device.to_owned(), id.to_owned(), clock::now());
    let found = db
        .write(move |tx| Ok(store::update_rule(tx, &owned, &rule_id, &draft, &now)?))
        .await
        .map_err(unavailable)?;
    if !found {
        return Err(not_found());
    }
    rule_of(db, device, id).await
}

/// Pauses or resumes a rule of `device`.
pub async fn set_enabled(
    db: &VaultDb,
    device: &str,
    id: &str,
    enabled: bool,
) -> Result<SyncRule, SyncRuleError> {
    let (owned, rule_id, now) = (device.to_owned(), id.to_owned(), clock::now());
    let found = db
        .write(move |tx| Ok(store::set_enabled(tx, &owned, &rule_id, enabled, &now)?))
        .await
        .map_err(unavailable)?;
    if !found {
        return Err(not_found());
    }
    rule_of(db, device, id).await
}

/// Deletes a rule of `device`; the files of both places stay (FR-006).
pub async fn delete(db: &VaultDb, device: &str, id: &str) -> Result<(), SyncRuleError> {
    let (owned, rule_id) = (device.to_owned(), id.to_owned());
    let found = db
        .write(move |tx| Ok(store::delete_rule(tx, &owned, &rule_id)?))
        .await
        .map_err(unavailable)?;
    if found {
        Ok(())
    } else {
        Err(not_found())
    }
}

/// The deletions of the rule `id` of `device` waiting for the user.
pub async fn pending_list(
    db: &VaultDb,
    device: &str,
    id: &str,
) -> Result<Vec<SyncRulePending>, SyncRuleError> {
    rule_of(db, device, id).await?;
    pending::list(db, device, id).await.map_err(unavailable)
}

/// The logged runs of the rule `id` of `device`, the latest first.
pub async fn runs(db: &VaultDb, device: &str, id: &str) -> Result<Vec<SyncRuleRun>, SyncRuleError> {
    rule_of(db, device, id).await?;
    let (device, id) = (device.to_owned(), id.to_owned());
    db.read(move |r| Ok(run_log::runs(r, &device, &id)))
        .await
        .map_err(unavailable)?
        .map_err(unavailable)
}

/// Up to `limit` file actions of a logged run of `device`, from `offset` on.
pub async fn run_items(
    db: &VaultDb,
    device: &str,
    run_id: &str,
    offset: u32,
    limit: u32,
) -> Result<Vec<SyncRuleRunItem>, SyncRuleError> {
    let (device, run_id) = (device.to_owned(), run_id.to_owned());
    db.read(move |r| Ok(run_log::items(r, &device, &run_id, offset, limit)))
        .await
        .map_err(unavailable)?
        .map_err(unavailable)
}

/// The log depth of `device`.
pub async fn log_depth(db: &VaultDb, device: &str) -> Result<u32, SyncRuleError> {
    let device = device.to_owned();
    db.read(move |r| Ok(run_log::depth(r, &device)))
        .await
        .map_err(unavailable)?
        .map_err(unavailable)
}

/// Sets the log depth of `device`; the logs of its rules shrink at once (FR-044).
pub async fn set_log_depth(db: &VaultDb, device: &str, depth: u32) -> Result<(), SyncRuleError> {
    if depth > MAX_LOG_DEPTH {
        return Err(SyncRuleError::new(
            SyncRuleErrorCode::InvalidDepth,
            "the log depth lies between 0 and 100",
        ));
    }
    let device = device.to_owned();
    db.write(move |tx| Ok(run_log::set_depth(tx, &device, depth)?))
        .await
        .map_err(unavailable)
}

fn place_error(error: FilesError) -> SyncRuleError {
    match error.code {
        FilesErrorCode::Unreachable => {
            SyncRuleError::new(SyncRuleErrorCode::Unreachable, error.message)
        }
        FilesErrorCode::ReadOnly => SyncRuleError::new(SyncRuleErrorCode::ReadOnly, error.message),
        FilesErrorCode::TooLarge => {
            SyncRuleError::new(SyncRuleErrorCode::InvalidIgnore, error.message)
        }
        _ => SyncRuleError::new(SyncRuleErrorCode::PlaceError, error.message),
    }
}

fn scan_error(error: ScanError) -> SyncRuleError {
    match error {
        ScanError::Unreachable { reason, .. } => {
            SyncRuleError::new(SyncRuleErrorCode::Unreachable, reason)
        }
        ScanError::Failed { reason, .. } => {
            SyncRuleError::new(SyncRuleErrorCode::PlaceError, reason)
        }
        ScanError::InvalidSource { reason } => {
            SyncRuleError::new(SyncRuleErrorCode::InvalidSource, reason)
        }
    }
}

/// The rule a preview is for: the stored rule `id`, a draft of it, or a new draft; and the state it
/// starts from. A draft that moves the places or turns the direction starts without state, as the
/// saved change would (data-model.md).
async fn preview_rule(
    db: &VaultDb,
    device: &str,
    own: &OwnPlaces,
    id: Option<&str>,
    draft: Option<SyncRuleDraft>,
) -> Result<(SyncRule, Vec<store::StateRow>), SyncRuleError> {
    let stored = match id {
        Some(id) => Some(rule_of(db, device, id).await?),
        None => None,
    };
    let rule = match (draft, &stored) {
        (Some(draft), _) => {
            let draft = validate(
                resolve_kind(draft, stored.as_ref()),
                &others(db, device, id).await?,
                own,
            )?;
            let source_kind = draft.kind();
            SyncRule {
                id: id.unwrap_or("preview").to_owned(),
                name: draft.name,
                source: draft.source,
                target: draft.target,
                source_kind,
                direction: draft.direction,
                delete_mode: draft.delete_mode,
                interval_secs: draft.interval_secs,
                enabled: draft.enabled,
                allow_decrypted: draft.allow_decrypted,
                created_at: String::new(),
                updated_at: String::new(),
                last_run_at: None,
                last_outcome: None::<SyncRuleOutcome>,
                last_error: None,
            }
        }
        (None, Some(stored)) => stored.clone(),
        (None, None) => return Err(not_found()),
    };
    let keeps_state = stored.as_ref().is_some_and(|stored| {
        stored.source == rule.source
            && stored.source_kind == rule.source_kind
            && stored.target == rule.target
            && stored.direction == rule.direction
    });
    if !keeps_state {
        return Ok((rule, Vec::new()));
    }
    let (owned, rule_id) = (device.to_owned(), rule.id.clone());
    let state = db
        .read(move |r| Ok(store::state(r, &owned, &rule_id)))
        .await
        .map_err(unavailable)?
        .map_err(unavailable)?;
    Ok((rule, state))
}

/// The open vault and this device.
pub(super) fn here(app: &AppHandle) -> Result<(VaultDb, String), SyncRuleError> {
    let state = app.state::<AppState>();
    let db = state.database().map_err(unavailable)?;
    if let Some(session) = app.state::<FileSyncState>().session() {
        return Ok((db, session.device.clone()));
    }
    let device = crate::storage::wm_session_commands::current_device_uuid(app, &db)
        .map_err(unavailable)?
        .to_string();
    Ok((db, device))
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
