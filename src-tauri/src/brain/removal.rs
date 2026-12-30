//! Permanent removal from the history (haex-brain FR-061, T068a): the owner's action in "KI →
//! Wissensbasis → Gespeicherte Quellen". Two window commands and nothing else: no chat tool and no
//! catalog action offers it, so no agent and not the assistant can call it. The confirmation
//! repeats what the dialog named; when the version holds something else by now, nothing goes.

use brain_core::actor::Actor;
use brain_kb::removal::{removable_versions, remove_version_as_named};
use brain_kb::{Env, KbError};
use brain_store::db::Transactions;
use brain_store::history_removal::NamedVersion;
use brain_store::source_repo::VersionOverview;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, Window};
use ts_rs::TS;
use uuid::Uuid;

use super::ports;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;

#[cfg(test)]
#[path = "removal_tests.rs"]
mod tests;

/// One stored source version and what goes with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct RemovableVersion {
    #[ts(type = "string")]
    pub id: Uuid,
    #[ts(type = "string")]
    pub source_id: Uuid,
    pub address: String,
    /// Milliseconds since 1970.
    #[ts(type = "number")]
    pub retrieved_at: i64,
    /// The commit of a repository version.
    pub revision: Option<String>,
    pub quotes: u32,
    pub full_copy: bool,
}

impl From<VersionOverview> for RemovableVersion {
    fn from(version: VersionOverview) -> Self {
        Self {
            id: version.version.as_uuid(),
            source_id: version.source_id.as_uuid(),
            address: version.locator,
            retrieved_at: version.retrieved_at.unix_seconds().saturating_mul(1000),
            revision: version.revision,
            quotes: u32::try_from(version.quotes).unwrap_or(u32::MAX),
            full_copy: version.full_copy,
        }
    }
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct BrainRemoveArgs {
    #[ts(type = "string")]
    pub id: Uuid,
    /// Kept with the record of the removal.
    pub reason: String,
    /// What the confirmation named.
    pub quotes: u32,
    pub full_copy: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "outcome", rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum BrainRemoval {
    /// `files_left` files of the full copy could not be deleted yet; a later pass retries.
    #[serde(rename_all = "camelCase")]
    Removed { files_left: u32 },
    /// The version is gone or holds something else than the confirmation named.
    Changed,
}

/// Only the app's own window may remove for good.
fn require_main(label: &str) -> Result<()> {
    if label == "main" {
        Ok(())
    } else {
        Err(HaexError::InvalidInput {
            reason: "permanent removal is only for the main window".to_string(),
        })
    }
}

fn failed(error: KbError) -> HaexError {
    HaexError::InvalidInput {
        reason: error.to_string(),
    }
}

fn joined(error: impl std::fmt::Display) -> HaexError {
    HaexError::Io {
        reason: format!("permanent removal join: {error}"),
    }
}

fn listed(db: &impl Transactions) -> Result<Vec<RemovableVersion>> {
    let versions = db
        .read(|r| removable_versions(r, &Actor::User))
        .map_err(failed)?;
    Ok(versions.into_iter().map(RemovableVersion::from).collect())
}

fn remove_confirmed(
    db: &impl Transactions,
    env: &Env<'_>,
    args: &BrainRemoveArgs,
) -> Result<BrainRemoval> {
    let named = NamedVersion {
        quotes: args.quotes.into(),
        full_copy: args.full_copy,
    };
    let reason = args.reason.trim();
    let outcome =
        remove_version_as_named(db, env, &Actor::User, args.id, reason, named).map_err(failed)?;
    Ok(match outcome {
        Some(outcome) => BrainRemoval::Removed {
            files_left: u32::try_from(outcome.files.failed.len()).unwrap_or(u32::MAX),
        },
        None => BrainRemoval::Changed,
    })
}

/// Every stored source version of the open vault.
#[tauri::command]
pub async fn brain_removable_versions(
    window: Window,
    state: State<'_, AppState>,
) -> Result<Vec<RemovableVersion>> {
    require_main(window.label())?;
    let db = active_database(&state)?;
    state
        .gate()
        .spawn_blocking(move || listed(&db))?
        .await
        .map_err(joined)?
}

/// Removes one source version for good, with everything made from it.
#[tauri::command]
pub async fn brain_remove_permanently(
    window: Window,
    app: AppHandle,
    args: BrainRemoveArgs,
) -> Result<BrainRemoval> {
    require_main(window.label())?;
    let state = app.state::<AppState>();
    let db = active_database(&state)?;
    let vault = state.active_name()?.ok_or(HaexError::VaultClosed)?;
    let ports = ports::open(&app, &db, &vault)
        .await
        .map_err(|error| HaexError::Io {
            reason: error.to_string(),
        })?;
    // The ports hold a blocking client: used and dropped off the async runtime.
    state
        .gate()
        .spawn_blocking(move || remove_confirmed(&db, &ports.env(), &args))?
        .await
        .map_err(joined)?
}
