//! `extension_background_activity_list` and `extension_background_activity_end`
//! (contracts/bridge-backend.md §2a, spec 110 FR-031): the one place where the user sees what
//! extensions keep running without a frame, and ends it. Both read and end through the registries
//! that own the items; they keep nothing of their own.

use serde::Serialize;
use tauri::{AppHandle, State};
use ts_rs::TS;
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::extensions::background::ActivityKind;
use crate::extensions::bridge::dispatch::Emit;
use crate::extensions::commands::frames::WindowEmitter;
use crate::extensions::host::ExtensionHost;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::query::Query;

/// One running item with the extension it belongs to.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct BackgroundItem {
    pub extension_id: String,
    pub extension_name: String,
    /// Whether the extension has a backend: only then does closing its last frame ask.
    pub has_backend: bool,
    #[ts(inline)]
    pub kind: ActivityKind,
    pub id: String,
    /// Milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub started_at: i64,
    pub keepable: bool,
}

/// Every item of every extension, named by `name_of`.
pub(crate) fn list(host: &ExtensionHost, name_of: impl Fn(Uuid) -> String) -> Vec<BackgroundItem> {
    host.extensions_with_activity()
        .into_iter()
        .flat_map(|extension| {
            let name = name_of(extension);
            let has_backend = host.has_backend(extension);
            host.background_activity(extension)
                .into_iter()
                .map(move |item| BackgroundItem {
                    extension_id: extension.to_string(),
                    extension_name: name.clone(),
                    has_backend,
                    kind: item.kind,
                    id: item.id,
                    started_at: item.started_at,
                    keepable: item.keepable,
                })
        })
        .collect()
}

/// Ends the matching items of `extension_id` (see [`ExtensionHost::end_background`]).
pub(crate) fn end(
    host: &ExtensionHost,
    emitter: &dyn Emit,
    extension_id: &str,
    kind: Option<ActivityKind>,
    id: Option<&str>,
) -> Result<()> {
    let extension = Uuid::parse_str(extension_id).map_err(|_| HaexError::ExtensionNotFound)?;
    host.end_background(emitter, extension, kind, id);
    Ok(())
}

/// What extensions have running: the items of all of them, with the extension's name.
#[tauri::command]
pub async fn extension_background_activity_list(
    state: State<'_, AppState>,
) -> Result<Vec<BackgroundItem>> {
    let db = active_database(&state)?;
    let host = state.extensions();
    let names: std::collections::HashMap<Uuid, String> = db
        .read(move |q| {
            let rows: Vec<(String, String)> = q.query_map(
                "SELECT id, COALESCE(display_name, name) FROM extensions",
                &[],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            Ok(rows
                .into_iter()
                .filter_map(|(id, name)| Uuid::parse_str(&id).ok().map(|id| (id, name)))
                .collect())
        })
        .await?;
    Ok(list(&host, |extension| {
        names.get(&extension).cloned().unwrap_or_default()
    }))
}

/// Ends one item (`kind` and `id`), all items of a kind, or all of the extension. Ending what is
/// gone is no error.
#[tauri::command]
pub async fn extension_background_activity_end(
    app: AppHandle,
    state: State<'_, AppState>,
    extension_id: String,
    kind: Option<ActivityKind>,
    id: Option<String>,
) -> Result<()> {
    active_database(&state)?;
    end(
        &state.extensions(),
        &WindowEmitter(app),
        &extension_id,
        kind,
        id.as_deref(),
    )
}

#[cfg(test)]
#[path = "background_tests.rs"]
mod background_tests;
