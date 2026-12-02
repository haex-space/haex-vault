//! The interface's read of the connections registry (spec 106, contracts/tauri-commands.md): one
//! command and one event for every iroh connection of the app, whatever it is used for.

use std::sync::Arc;

use tauri::{AppHandle, Runtime, State};

use crate::error::HaexError;
use crate::sync::connections::{ConnectionEntry, ConnectionRegistry};
use crate::sync::events::{self, CONNECTIONS_CHANGED};
use crate::sync::link::join_task::LinkJoin;
use crate::sync::registry::SyncRegistry;

type Result<T> = std::result::Result<T, HaexError>;

/// Reads a device's endpoint id written as 64 hex characters.
fn parse_remote(text: &str) -> Result<[u8; 32]> {
    crate::sync::presence::decode_hex(text)
        .ok()
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
        .ok_or_else(|| HaexError::InvalidInput {
            reason: "an endpoint id has 64 hex characters".into(),
        })
}

/// The entries of `remote` (every one when it is `None`) from the registry of the sync node, when
/// a vault session runs, and from the one of the link endpoint, when a join runs.
pub fn entries(
    node: Option<&ConnectionRegistry>,
    join: &ConnectionRegistry,
    remote: Option<&str>,
) -> Result<Vec<ConnectionEntry>> {
    let remote = remote.map(parse_remote).transpose()?;
    let mut found = node
        .map(|registry| registry.entries_of(remote.as_ref()))
        .unwrap_or_default();
    found.extend(join.entries_of(remote.as_ref()));
    Ok(found)
}

/// How the open connections reach the other devices; with `remote_id`, only the ones to that device.
#[tauri::command]
pub fn connection_paths(
    remote_id: Option<String>,
    registry: State<'_, Arc<SyncRegistry>>,
    join: State<'_, LinkJoin>,
) -> Result<Vec<ConnectionEntry>> {
    let runtime = registry.get();
    entries(
        runtime
            .as_ref()
            .map(|runtime| &**runtime.node.connections()),
        join.connections(),
        remote_id.as_deref(),
    )
}

/// Tells the interface which devices' connections changed, so it reads `connection_paths` again.
pub fn forward_changes<R: Runtime>(registry: &ConnectionRegistry, app: &AppHandle<R>) {
    let app = app.clone();
    let event_app = app.clone();
    registry.on_change(Arc::new(move |remote| {
        events::emit(&event_app, CONNECTIONS_CHANGED, vec![remote]);
    }));
    // The endpoint may accept a connection before its runtime is published and before this sink
    // is installed. Notify mounted views about every current remote after they can read the node.
    let mut remotes: Vec<_> = registry
        .entries_of(None)
        .into_iter()
        .map(|entry| entry.remote_id)
        .collect();
    remotes.sort_unstable();
    remotes.dedup();
    if !remotes.is_empty() {
        events::emit(&app, CONNECTIONS_CHANGED, remotes);
    }
}

#[cfg(test)]
#[path = "connection_commands_tests.rs"]
mod tests;
