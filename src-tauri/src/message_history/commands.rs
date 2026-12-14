//! The commands of the message history (spec 117 `contracts/commands.md`).
//!
//! The list merges the kept toasts, the diagnostic log and the extension logs of this device
//! (`merge.rs`, research R6), through the filters of kind, source and text (user story 3). A ticket
//! is drafted from an entry and its neighbours by `report::ticket` (user story 4).

use std::collections::HashMap;
use std::path::PathBuf;

use tauri::{AppHandle, State};
use uuid::Uuid;

use super::session::{Sessions, SESSIONS};
use super::store::{self, Bound};
use super::types::{
    MessageHistoryEntry, MessageHistoryEntryRef, MessageHistoryPage, MessageHistoryQuery,
    MessageHistoryReach, MessageHistorySource, MessageHistoryTicket, MessageHistoryToast,
};
use super::{merge, sources};
use crate::diagnostic_log::now_ms;
use crate::error::{HaexError, Result};
use crate::extensions::logs;
use crate::report::scrub::ScrubValues;
use crate::report::ticket::{self, Environment};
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
    let (db, device, folder) = open(&app, &state)?;
    list(&db, device, folder, query, now_ms()).await
}

/// The neighbours of the moment `at` from every source (research R8).
#[tauri::command]
pub async fn message_history_around(
    app: AppHandle,
    state: State<'_, AppState>,
    at: i64,
    source: MessageHistorySource,
    key: String,
) -> Result<Vec<MessageHistoryEntry>> {
    let (db, device, folder) = open(&app, &state)?;
    around(&db, device, folder, at, Some((source, key)), now_ms()).await
}

/// How far back each source reaches (FR-008).
#[tauri::command]
pub async fn message_history_reach(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<MessageHistoryReach> {
    let (db, device, folder) = open(&app, &state)?;
    reach(&db, device, folder, now_ms()).await
}

/// The draft of a bug ticket about `entry` and its neighbours; opens and sends nothing (research
/// R10).
#[tauri::command]
pub async fn message_history_ticket(
    app: AppHandle,
    state: State<'_, AppState>,
    entry: MessageHistoryEntryRef,
) -> Result<MessageHistoryTicket> {
    let (db, device, folder) = open(&app, &state)?;
    let environment = Environment::of_device(crate::diagnostic_log::status().level.as_str());
    ticket_for(
        &db,
        device,
        folder,
        entry,
        &environment,
        &device_values(&app),
        now_ms(),
    )
    .await
}

/// The personal details of this device; on Android the app's data folder stands for the home
/// folder.
fn device_values(app: &AppHandle) -> ScrubValues {
    let values = ScrubValues::from_device();
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        if let Ok(folder) = app.path().app_data_dir() {
            return values.with_home(folder.to_string_lossy().into_owned());
        }
    }
    let _ = app;
    values
}

/// The open vault, this device and the vault's log folder (none when it has no name).
fn open(app: &AppHandle, state: &State<'_, AppState>) -> Result<(VaultDb, Uuid, Option<PathBuf>)> {
    let db = active_database(state)?;
    let device = match SESSIONS.device() {
        Some(device) => device,
        None => crate::storage::wm_session_commands::current_device_uuid(app, &db)?,
    };
    let folder = crate::diagnostic_log::commands::log_folder(app, state).ok();
    Ok((db, device, folder))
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

/// [`message_history_list`] for `device` at `now`, with the log of `folder`.
pub(crate) async fn list(
    db: &VaultDb,
    device: Uuid,
    folder: Option<PathBuf>,
    query: MessageHistoryQuery,
    now: i64,
) -> Result<MessageHistoryPage> {
    let limit = query.limit.clamp(1, MAX_LIMIT) as usize;
    let filter = merge::Filter::of(&query);
    let (with_toasts, with_extensions) = (
        filter.wants(MessageHistorySource::Toast),
        filter.wants(MessageHistorySource::Extension),
    );
    let bound = match (query.newer_than, query.older_than) {
        (Some(cursor), _) => Bound::NewerThan(cursor),
        (None, Some(cursor)) => Bound::OlderThan(cursor),
        (None, None) => Bound::Newest,
    };
    let (records, log_readable) = if filter.wants(MessageHistorySource::Log) {
        match sources::read_log(folder).await {
            Some(records) => (records, true),
            None => (Vec::new(), false),
        }
    } else {
        (Vec::new(), true)
    };
    let log = merge::ordered(records.into_iter().map(merge::log_entry), &bound);
    let (entries, more) = db
        .read(move |q| {
            let toasts = if with_toasts {
                store::list_page(q, device, now, &bound, store::MAX_ROWS as u32)?
            } else {
                Vec::new()
            };
            let names = if with_extensions {
                logs::names(q)?
            } else {
                HashMap::new()
            };
            let mut error = None;
            let mut streams: Vec<Box<dyn Iterator<Item = MessageHistoryEntry> + '_>> =
                vec![Box::new(toasts.into_iter()), Box::new(log.into_iter())];
            if with_extensions {
                streams.push(Box::new(sources::ExtensionStream::new(
                    q, device, &bound, &names, &mut error,
                )));
            }
            let page = merge::page(streams, &bound, limit, &filter);
            match error {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
        .await?;
    Ok(MessageHistoryPage {
        entries,
        more,
        log_readable,
    })
}

/// [`message_history_around`] for `device` at `now`, with the log of `folder`. A log that cannot be
/// read leaves its lines out; the page has already said so.
pub(crate) async fn around(
    db: &VaultDb,
    device: Uuid,
    folder: Option<PathBuf>,
    at: i64,
    anchor: Option<(MessageHistorySource, String)>,
    now: i64,
) -> Result<Vec<MessageHistoryEntry>> {
    let near = |moment: i64| (moment - at).abs() <= merge::AROUND_MS;
    let log: Vec<_> = sources::read_log(folder)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|record| near(record.at_ms))
        .map(merge::log_entry)
        .collect();
    let (since, until) = (at - merge::AROUND_MS, at + merge::AROUND_MS);
    db.read(move |q| {
        let rows = store::MAX_ROWS as u32;
        let toasts = store::list_window(q, device, now, since, until, rows)?;
        let names = logs::names(q)?;
        let nearest = merge::AROUND_MAX as i64;
        let mut extension_entries = logs::read_beyond(q, device, (at, i64::MAX), true, nearest)?;
        extension_entries.extend(logs::read_beyond(
            q,
            device,
            (at, i64::MIN),
            false,
            nearest,
        )?);
        if let Some(id) = anchor
            .as_ref()
            .filter(|(source, _)| *source == MessageHistorySource::Extension)
            .and_then(|(_, key)| key.parse::<i64>().ok())
        {
            extension_entries.extend(logs::read_by_id(q, device, id)?);
        }
        let extensions = extension_entries
            .into_iter()
            .filter(|entry| entry.created_at >= since && entry.created_at <= until)
            .map(|entry| {
                let name = names.get(&entry.extension_id).cloned();
                merge::extension_entry(entry, name.as_deref())
            });
        Ok(merge::around(
            at,
            anchor,
            toasts.into_iter().chain(log).chain(extensions),
        ))
    })
    .await
}

/// [`message_history_ticket`] for `device` at `now`, with the log of `folder`.
pub(crate) async fn ticket_for(
    db: &VaultDb,
    device: Uuid,
    folder: Option<PathBuf>,
    entry: MessageHistoryEntryRef,
    environment: &Environment,
    values: &ScrubValues,
    now: i64,
) -> Result<MessageHistoryTicket> {
    let anchor = Some((entry.source, entry.key.clone()));
    let near = around(db, device, folder, entry.at, anchor, now).await?;
    let found = near
        .iter()
        .find(|near| near.source == entry.source && near.key == entry.key)
        .ok_or_else(|| HaexError::NotFound {
            name: format!(
                "message history entry {}:{}",
                entry.source.as_str(),
                entry.key
            ),
        })?;
    Ok(ticket::draft(found, &near, environment, values))
}

/// [`message_history_reach`] for `device` at `now`, with the log of `folder`.
pub(crate) async fn reach(
    db: &VaultDb,
    device: Uuid,
    folder: Option<PathBuf>,
    now: i64,
) -> Result<MessageHistoryReach> {
    let log = sources::read_log(folder)
        .await
        .and_then(|records| sources::oldest_record(&records));
    let (toasts, extensions) = db
        .read(move |q| Ok((store::oldest(q, device, now)?, logs::oldest(q, device)?)))
        .await?;
    Ok(MessageHistoryReach {
        toasts,
        log,
        extensions,
    })
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "commands_sources_tests.rs"]
mod sources_tests;
