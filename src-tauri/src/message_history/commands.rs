//! The commands of the message history (spec 117 `contracts/commands.md`).
//!
//! The list holds the kept toasts for now; the log lines and the extension entries join it with
//! user story 2 (`merge.rs`), the filters with user story 3.

use tauri::{AppHandle, State};
use uuid::Uuid;

use super::session::{Sessions, SESSIONS};
use super::store::{self, Bound};
use super::types::{
    MessageHistoryPage, MessageHistoryQuery, MessageHistorySource, MessageHistoryToast,
};
use crate::diagnostic_log::now_ms;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::vault_gate::VaultDb;

/// The longest id of a toast the recorder may send.
const MAX_ID: usize = 128;
/// The most entries of one page.
pub const MAX_LIMIT: u32 = 200;

/// The token of the open vault's message history session; `null` while no vault is open.
#[tauri::command]
pub fn message_history_session() -> Option<String> {
    SESSIONS.token()
}

/// Keeps a toast of the open vault. A toast with another token than the open session's is dropped
/// without an error (research R3).
#[tauri::command]
pub async fn message_history_record(
    state: State<'_, AppState>,
    session_id: String,
    toast: MessageHistoryToast,
) -> Result<()> {
    if SESSIONS.device_for(&session_id).is_none() {
        return Ok(());
    }
    let db = active_database(&state)?;
    record_for(&SESSIONS, &db, &session_id, toast, now_ms()).await
}

/// A page of the history of this device, newest first (`newerThan`: nearest first).
#[tauri::command]
pub async fn message_history_list(
    app: AppHandle,
    state: State<'_, AppState>,
    query: MessageHistoryQuery,
) -> Result<MessageHistoryPage> {
    let db = active_database(&state)?;
    let device = match SESSIONS.device() {
        Some(device) => device,
        None => crate::storage::wm_session_commands::current_device_uuid(&app, &db)?,
    };
    list(&db, device, query, now_ms()).await
}

/// [`message_history_record`] against `sessions`: writes the toast and prunes, in one transaction,
/// and announces it to the open page.
pub(crate) async fn record_for(
    sessions: &Sessions,
    db: &VaultDb,
    session_id: &str,
    toast: MessageHistoryToast,
    now: i64,
) -> Result<()> {
    let Some(device) = sessions.device_for(session_id) else {
        return Ok(());
    };
    if toast.id.is_empty() || toast.id.len() > MAX_ID {
        return Err(HaexError::InvalidInput {
            reason: "the id of a toast is empty or too long".to_owned(),
        });
    }
    db.write(move |tx| {
        store::upsert(tx, device, &toast)?;
        store::prune(tx, device, now)?;
        Ok(())
    })
    .await?;
    super::notify::appended();
    Ok(())
}

/// [`message_history_list`] for `device` at `now`.
pub(crate) async fn list(
    db: &VaultDb,
    device: Uuid,
    query: MessageHistoryQuery,
    now: i64,
) -> Result<MessageHistoryPage> {
    let limit = query.limit.clamp(1, MAX_LIMIT);
    if !query.sources.is_empty() && !query.sources.contains(&MessageHistorySource::Toast) {
        return Ok(MessageHistoryPage {
            entries: Vec::new(),
            more: false,
            log_readable: true,
        });
    }
    let bound = match (query.newer_than, query.older_than) {
        (Some(cursor), _) => Bound::NewerThan(cursor),
        (None, Some(cursor)) => Bound::OlderThan(cursor),
        (None, None) => Bound::Newest,
    };
    let mut entries = db
        .read(move |q| store::list_page(q, device, now, &bound, limit + 1))
        .await?;
    let more = entries.len() > limit as usize;
    entries.truncate(limit as usize);
    Ok(MessageHistoryPage {
        entries,
        more,
        log_readable: true,
    })
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
