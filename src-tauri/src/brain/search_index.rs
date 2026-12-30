//! Keeps the search index of this device in step with what arrived by synchronisation (spec 133,
//! FR-008). haex-brain indexes the claims and texts it writes itself; the index is local to a
//! device, so rows that another device wrote have no entry until it is rebuilt here: once after the
//! vault opened and after each burst of changes of claims or page texts.

use std::time::Duration;

use brain_store::db::Transactions;
use brain_store::error::StoreResult;
use brain_store::{fts, page_fts};
use tauri::{AppHandle, Manager, Runtime};
use uuid::Uuid;

use crate::device::commands::resolve_vault_device_uuid;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::vault_events::follow_changes;
use crate::vault_gate::VaultDb;

#[cfg(test)]
#[path = "search_index_tests.rs"]
mod tests;

/// A sync arrives in bursts.
const SETTLE: Duration = Duration::from_secs(5);

/// The tables the two indexes are made of.
fn concerns_index(table: &str) -> bool {
    matches!(
        table,
        "claim" | "claim_revision" | "page_version" | "page_version_parent"
    )
}

/// Rebuilds the index until the vault closes.
pub fn watch<R: Runtime>(app: &AppHandle<R>) {
    watch_settled(app, SETTLE);
}

fn watch_settled<R: Runtime>(app: &AppHandle<R>, settle: Duration) {
    let state = app.state::<AppState>();
    let changes = state.vault_changes().subscribe();
    let gate = state.gate().clone();
    let app = app.clone();
    let follow = follow_changes(changes, gate.token(), settle, concerns_index, move || {
        let app = app.clone();
        async move {
            if let Err(error) = pass(&app).await {
                log::warn!("knowledge base: the search index was not rebuilt: {error}");
            }
        }
    });
    if let Err(error) = gate.spawn(follow) {
        log::warn!("knowledge base: the search index will not follow changes: {error}");
    }
}

async fn pass<R: Runtime>(app: &AppHandle<R>) -> Result<()> {
    let state = app.state::<AppState>();
    let db = state.database()?;
    let device = resolve_vault_device_uuid(app, &db).await?;
    let failed = |error: String| HaexError::Io { reason: error };
    state
        .gate()
        .spawn_blocking(move || rebuild(&db, device))?
        .await
        .map_err(|error| failed(error.to_string()))?
        .map_err(|error| failed(error.to_string()))
}

// ponytail: rebuilds everything, about 3.4 s for 20,000 claims in an unoptimised build; reindex the
// changed rows alone when that is slow.
fn rebuild(db: &VaultDb, device: Uuid) -> StoreResult<()> {
    let device = device.to_string();
    Transactions::write(db, |tx| {
        fts::rebuild(tx, &device)?;
        page_fts::rebuild(tx, &device)?;
        Ok(())
    })
}
