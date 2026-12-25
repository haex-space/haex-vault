//! Carrying out the permanent removals of the knowledge base on this device (haex-brain FR-061, its
//! T051): once after the vault opened, and a few seconds after rows of the knowledge base changed,
//! from this device or received from another one. `brain-store` decides what goes: the local files
//! of removed full copies, and rows of a removed source that another device wrote before it knew of
//! the removal. A run with nothing to do writes nothing, and one that failed is made up for by the
//! next.

use std::time::Duration;

use brain_store::error::StoreResult;
use brain_store::history_removal::{apply_pending_removals, ApplyReport};
use tauri::{AppHandle, Manager, Runtime};
use uuid::Uuid;

use super::ports::{SystemClock, VaultBlobs};
use crate::device::commands::resolve_vault_device_uuid;
use crate::error::{HaexError, Result};
use crate::instances::paths::vault_paths;
use crate::state::AppState;
use crate::vault_events::follow_changes;
use crate::vault_gate::VaultDb;

#[cfg(test)]
#[path = "removals_tests.rs"]
mod tests;

/// How long changes are collected: a sync arrives in bursts, and a removal may reach this device
/// in another batch than the rows it is about.
const SETTLE: Duration = Duration::from_secs(5);

/// Whether a change of `table` may leave something to remove: a removal itself, or a row that a
/// removal of its source or revision takes along.
fn concerns_removals(table: &str) -> bool {
    matches!(
        table,
        "removed_content"
            | "removed_content_blob"
            | "source_version"
            | "source_extraction"
            | "quote"
            | "full_copy"
            | "full_copy_extraction"
            | "rendering"
            | "proposal"
    )
}

/// Applies the pending removals once after the vault opened and again after changes of the
/// knowledge base, until the vault closes.
pub fn watch<R: Runtime>(app: &AppHandle<R>) {
    watch_settled(app, SETTLE);
}

fn watch_settled<R: Runtime>(app: &AppHandle<R>, settle: Duration) {
    let state = app.state::<AppState>();
    let changes = state.vault_changes().subscribe();
    let gate = state.gate().clone();
    let app = app.clone();
    let follow = follow_changes(
        changes,
        gate.token(),
        settle,
        concerns_removals,
        move || {
            let app = app.clone();
            async move {
                if let Err(error) = pass(&app).await {
                    log::warn!("knowledge base: applying permanent removals failed: {error}");
                }
            }
        },
    );
    if let Err(error) = gate.spawn(follow) {
        log::warn!("knowledge base: permanent removals will not be applied: {error}");
    }
}

async fn pass<R: Runtime>(app: &AppHandle<R>) -> Result<()> {
    let state = app.state::<AppState>();
    let db = state.database()?;
    let vault = state.active_name()?.ok_or(HaexError::VaultClosed)?;
    let device = resolve_vault_device_uuid(app, &db).await?;
    let blobs = VaultBlobs::new(&vault_paths(app)?, &vault);
    let applied = state
        .gate()
        .spawn_blocking(move || apply(&db, &blobs, device))?
        .await
        .map_err(|error| HaexError::Io {
            reason: format!("permanent removals join: {error}"),
        })?;
    match applied {
        Ok(report) => log_outcome(&report),
        Err(error) => log::warn!("knowledge base: applying permanent removals failed: {error}"),
    }
    Ok(())
}

fn apply(db: &VaultDb, blobs: &VaultBlobs, device: Uuid) -> StoreResult<ApplyReport> {
    apply_pending_removals(db, blobs, &device.to_string(), &SystemClock)
}

/// Counts only: a hash would name content the user had removed.
fn log_outcome(report: &ApplyReport) {
    if !report.deleted.is_empty() {
        log::info!(
            "knowledge base: deleted {} files of removed sources",
            report.deleted.len()
        );
    }
    if !report.failed.is_empty() {
        log::warn!(
            "knowledge base: {} files of removed sources could not be deleted yet",
            report.failed.len()
        );
    }
}
