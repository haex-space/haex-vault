//! When the pass runs on its own (spec 119 FR-010): once after the vault opened, and a few seconds
//! after contacts changed in the vault, from this device or received from another one. The pass
//! waits for a run of the sync with a phone and holds the next one while it merges.

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

use crate::contacts::access::Caller;
use crate::contacts::phone::trigger::PhoneRuns;
use crate::state::AppState;
use crate::vault_events::follow_changes;

/// How long changes are collected: a sync arrives in bursts, and a person edits in several steps.
const SETTLE: Duration = Duration::from_secs(5);

/// Whether a change of `table` may make a duplicate: the contacts and their values. What a merge
/// writes about itself, and the links of a phone, are left out.
fn concerns_duplicates(table: &str) -> bool {
    matches!(table, "haex_contacts" | "haex_contacts_values")
}

/// Runs the pass once after the vault opened and again after changes of contacts, until it closes.
pub fn watch<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    let changes = state.vault_changes().subscribe();
    let gate = state.gate().clone();
    let app = app.clone();
    let follow = follow_changes(
        changes,
        gate.token(),
        SETTLE,
        concerns_duplicates,
        move || {
            let app = app.clone();
            async move { pass(&app).await }
        },
    );
    if let Err(error) = gate.spawn(follow) {
        log::warn!("contacts: duplicates will not be merged on their own: {error}");
    }
}

async fn pass<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    let Ok(db) = crate::state_utils::active_database(&state) else {
        return;
    };
    let service = crate::contacts::service::ContactsService::new(db);
    let runs = app
        .try_state::<Arc<PhoneRuns>>()
        .map(|runs| Arc::clone(&runs));
    let caller = Caller::Internal {
        feature: "duplicates",
    };
    let worked = state.gate().spawn_blocking(move || {
        let _held = runs.as_ref().map(|runs| runs.hold());
        tauri::async_runtime::block_on(service.duplicates_pass(&caller))
    });
    match worked {
        Ok(task) => {
            if let Ok(Err(error)) = task.await {
                log::warn!("contacts: the search for duplicates failed: {error}");
            }
        }
        Err(error) => log::warn!("contacts: the search for duplicates could not start: {error}"),
    }
}
