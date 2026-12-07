//! Reading and writing the exclusion file of a rule's source.

use super::super::manage::{self, SyncRuleIgnore};
use super::super::model::{SyncRule, SyncRuleSide};
use super::super::rules::{SyncRuleError, SyncRuleErrorCode};
use super::super::schedule::Command;
use super::super::service::{open_rule_place, open_rule_place_for, FileSyncState};
use super::{here, place_error, rule_of, scan_error};
use crate::files::access::Want;
use crate::files::FilesErrorCode;
use tauri::{AppHandle, Manager};

/// Opens the source to write, or to read with the reason it cannot be written.
pub(super) async fn open_source(
    app: &AppHandle,
    rule: &SyncRule,
) -> Result<(Box<dyn super::super::place::Place>, Option<String>), SyncRuleError> {
    match open_rule_place(app, rule, SyncRuleSide::Source).await {
        Ok(place) => Ok((place, None)),
        Err(error)
            if matches!(
                error.code,
                FilesErrorCode::ReadOnly | FilesErrorCode::NoAccess
            ) =>
        {
            let place = open_rule_place_for(app, rule, SyncRuleSide::Source, Want::Read)
                .await
                .map_err(place_error)?;
            Ok((place, Some(error.message)))
        }
        Err(error) => Err(place_error(error)),
    }
}

/// The exclusions do not apply to a file rule, so its editor is refused (spec 074 FR-010).
pub(super) fn not_for_a_file_rule(rule: &SyncRule) -> Result<(), SyncRuleError> {
    if rule.is_file_rule() {
        return Err(SyncRuleError::new(
            SyncRuleErrorCode::FileRule,
            "exclusions apply to folders, not to a rule for one file",
        ));
    }
    Ok(())
}

pub(super) async fn ignore_of(
    app: &AppHandle,
    rule: &SyncRule,
) -> Result<SyncRuleIgnore, SyncRuleError> {
    let (source, read_only) = open_source(app, rule).await?;
    let target = open_rule_place_for(app, rule, SyncRuleSide::Target, Want::Read)
        .await
        .map_err(place_error)?;
    manage::ignore_get(source.as_ref(), target.as_ref(), read_only)
        .await
        .map_err(scan_error)
}

#[tauri::command]
pub async fn sync_rules_ignore_get(
    app: AppHandle,
    id: String,
) -> Result<SyncRuleIgnore, SyncRuleError> {
    let (db, device) = here(&app)?;
    let rule = rule_of(&db, &device, &id).await?;
    not_for_a_file_rule(&rule)?;
    ignore_of(&app, &rule).await
}

/// Writes the exclusion file of the source; the rule runs with it after.
#[tauri::command]
pub async fn sync_rules_ignore_set(
    app: AppHandle,
    id: String,
    content: String,
) -> Result<SyncRuleIgnore, SyncRuleError> {
    let (db, device) = here(&app)?;
    let rule = rule_of(&db, &device, &id).await?;
    not_for_a_file_rule(&rule)?;
    let (source, read_only) = open_source(&app, &rule).await?;
    if let Some(reason) = read_only {
        return Err(SyncRuleError::new(SyncRuleErrorCode::ReadOnly, reason));
    }
    manage::ignore_set(source.as_ref(), &content)
        .await
        .map_err(|error| {
            if error.code == FilesErrorCode::NoAccess {
                SyncRuleError::new(SyncRuleErrorCode::ReadOnly, error.message)
            } else {
                place_error(error)
            }
        })?;
    app.state::<FileSyncState>().send(Command::Run(id));
    ignore_of(&app, &rule).await
}
