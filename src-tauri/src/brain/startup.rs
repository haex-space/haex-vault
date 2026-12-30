//! What the knowledge base needs on this device without being asked (haex-brain T070). Once after
//! the vault opened: the pending permanent removals are applied (FR-061), the report of where this
//! device's full copies lie is refreshed (FR-093) and upkeep runs (FR-048, FR-050). A few seconds
//! after rows of the knowledge base changed, from this device or received from another one, the
//! first two run again; upkeep also follows every intake inside `brain-kb`. What goes and what is
//! marked is decided by the crates. A step that failed is made up for by the next run.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use brain_kb::upkeep;
use brain_store::archive_report;
use brain_store::db::Transactions;
use brain_store::error::StoreResult;
use brain_store::history_removal::{apply_pending_removals, ApplyReport};
use tauri::{AppHandle, Manager, Runtime};
use uuid::Uuid;

use super::ports::{Ports, SystemClock, VaultBlobs};
use super::settings;
use crate::device::commands::resolve_vault_device_uuid;
use crate::error::{HaexError, Result};
use crate::instances::paths::vault_paths;
use crate::state::AppState;
use crate::vault_events::follow_changes;
use crate::vault_gate::VaultDb;

#[cfg(test)]
#[path = "startup_tests.rs"]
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

/// Runs the passes until the vault closes: the first one after it opened, with upkeep, and one
/// after each burst of changes of the knowledge base.
pub fn watch<R: Runtime>(app: &AppHandle<R>) {
    watch_settled(app, SETTLE);
}

fn watch_settled<R: Runtime>(app: &AppHandle<R>, settle: Duration) {
    let state = app.state::<AppState>();
    let changes = state.vault_changes().subscribe();
    let gate = state.gate().clone();
    let app = app.clone();
    // Cleared once upkeep ran after this opening.
    let upkeep_due = Arc::new(AtomicBool::new(true));
    let follow = follow_changes(
        changes,
        gate.token(),
        settle,
        concerns_removals,
        move || {
            let app = app.clone();
            let upkeep_due = upkeep_due.clone();
            async move {
                if let Err(error) = pass(&app, &upkeep_due).await {
                    log::warn!("knowledge base: the pass after a change failed: {error}");
                }
            }
        },
    );
    if let Err(error) = gate.spawn(follow) {
        log::warn!("knowledge base: it will not be looked after: {error}");
    }
}

async fn pass<R: Runtime>(app: &AppHandle<R>, upkeep_due: &Arc<AtomicBool>) -> Result<()> {
    let state = app.state::<AppState>();
    let db = state.database()?;
    let vault = state.active_name()?.ok_or(HaexError::VaultClosed)?;
    let device = resolve_vault_device_uuid(app, &db).await?;
    let paths = vault_paths(app)?;
    // Only upkeep needs them: removals and the report go on without.
    let settings = if upkeep_due.load(Ordering::Acquire) {
        settings::load(&db)
            .await
            .inspect_err(|error| log::warn!("knowledge base: upkeep failed: {error}"))
            .ok()
    } else {
        None
    };
    let upkeep_due = upkeep_due.clone();
    state
        .gate()
        .spawn_blocking(move || {
            match apply(&db, &VaultBlobs::new(&paths, &vault), device) {
                Ok(report) => log_outcome(&report),
                Err(error) => {
                    log::warn!("knowledge base: applying permanent removals failed: {error}");
                }
            }
            if let Err(error) = refresh(&db, device) {
                log::warn!("knowledge base: reporting the full copies failed: {error}");
            }
            let Some(settings) = settings else {
                return;
            };
            // Built and dropped here: the ports hold a blocking client.
            let ran = Ports::new(&paths, &vault, settings, device)
                .map_err(|error| error.to_string())
                .and_then(|ports| {
                    Transactions::write(&db, |tx| upkeep::run(tx, &ports.env()))
                        .map_err(|error| error.to_string())
                });
            match ran {
                Ok(_) => upkeep_due.store(false, Ordering::Release),
                Err(error) => log::warn!("knowledge base: upkeep failed: {error}"),
            }
        })?
        .await
        .map_err(|error| HaexError::Io {
            reason: format!("knowledge base pass join: {error}"),
        })
}

fn apply(db: &VaultDb, blobs: &VaultBlobs, device: Uuid) -> StoreResult<ApplyReport> {
    apply_pending_removals(db, blobs, &device.to_string(), &SystemClock)
}

/// A vault without a full copy on this device writes nothing.
fn refresh(db: &VaultDb, device: Uuid) -> StoreResult<usize> {
    Transactions::write(db, |tx| {
        archive_report::refresh(tx, &device.to_string(), &SystemClock)
    })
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
