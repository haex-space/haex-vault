//! The kept toasts in `haex_message_history_no_sync` (spec 117 data-model): one row per toast,
//! replaced by its id, bounded to 30 days and the newest 500 of this device. Rows of another device
//! (a vault file copied from there) are never listed and never pruned here.

use haex_crdt::rusqlite::{params, Row};
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use super::types::{
    MessageHistoryCursor, MessageHistoryEntry, MessageHistoryKind, MessageHistorySource,
    MessageHistoryToast,
};
use crate::storage::query::Query;

/// The longest title or description, in bytes, like a message of the log (spec 098 `MAX_TEXT`).
pub const MAX_TEXT: usize = 8 * 1024;
/// The mark of a cut text, as the diagnostic log writes it.
const CUT: &str = " …[cut]";
/// How long a toast is kept.
pub const MAX_AGE_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// How many toasts of this device are kept.
pub const MAX_ROWS: i64 = 500;

const SOURCE: &str = "toast";
const COLUMNS: &str = "id, kind, title, description, origin, first_at, last_at, repeats";

/// Where a page starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    /// The newest entries, newest first.
    Newest,
    /// The entries before the cursor, newest first.
    OlderThan(MessageHistoryCursor),
    /// The entries after the cursor, nearest (oldest) first.
    NewerThan(MessageHistoryCursor),
}

/// Writes `toast` for `device`, or replaces the row of its id: kind and texts are replaced, the
/// last time and the repeats only grow, the first time and the origin stay.
pub fn upsert(
    tx: &mut CrdtTransaction<'_>,
    device: Uuid,
    toast: &MessageHistoryToast,
) -> haex_crdt::Result<()> {
    let first_at = toast.first_at.min(toast.last_at);
    tx.execute(
        "INSERT INTO haex_message_history_no_sync \
         (id, vault_device_uuid, kind, title, description, origin, first_at, last_at, repeats) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
         ON CONFLICT(id) DO UPDATE SET \
           kind = excluded.kind, \
           title = excluded.title, \
           description = excluded.description, \
           last_at = MAX(last_at, excluded.last_at), \
           repeats = MAX(repeats, excluded.repeats)",
        params![
            toast.id,
            device.to_string(),
            toast.kind.as_str(),
            cut(&toast.title),
            toast.description.as_deref().map(cut),
            cut(&toast.origin),
            first_at,
            toast.last_at,
            toast.repeats.max(1),
        ],
    )?;
    Ok(())
}

/// Deletes the rows of `device` older than 30 days and those beyond its newest 500, in one
/// statement; returns how many went.
pub fn prune(tx: &mut CrdtTransaction<'_>, device: Uuid, now: i64) -> haex_crdt::Result<usize> {
    tx.execute(
        "DELETE FROM haex_message_history_no_sync WHERE vault_device_uuid = ?1 AND ( \
           last_at < ?2 OR id IN ( \
             SELECT id FROM haex_message_history_no_sync WHERE vault_device_uuid = ?1 \
             ORDER BY last_at DESC, id DESC LIMIT -1 OFFSET ?3))",
        params![device.to_string(), now - MAX_AGE_MS, MAX_ROWS],
    )
}

/// A page of the toasts of `device` that are not older than 30 days at `now`.
pub fn list_page(
    q: &mut impl Query,
    device: Uuid,
    now: i64,
    bound: &Bound,
    limit: u32,
) -> haex_crdt::Result<Vec<MessageHistoryEntry>> {
    let device = device.to_string();
    let floor = now - MAX_AGE_MS;
    let limit = i64::from(limit);
    let rows = match bound {
        Bound::Newest => q.query_map(
            &format!(
                "SELECT {COLUMNS} FROM haex_message_history_no_sync \
                 WHERE vault_device_uuid = ?1 AND last_at >= ?2 \
                 ORDER BY last_at DESC, id DESC LIMIT ?3"
            ),
            params![device, floor, limit],
            entry,
        )?,
        // `(last_at, 'toast', id) < (at, source, key)`, spelled out (`?4` is 'toast').
        Bound::OlderThan(cursor) => q.query_map(
            &format!(
                "SELECT {COLUMNS} FROM haex_message_history_no_sync \
                 WHERE vault_device_uuid = ?1 AND last_at >= ?2 AND ( \
                   last_at < ?3 OR (last_at = ?3 AND ( \
                     ?4 < ?5 OR (?4 = ?5 AND id < ?6)))) \
                 ORDER BY last_at DESC, id DESC LIMIT ?7"
            ),
            params![
                device,
                floor,
                cursor.at,
                SOURCE,
                cursor.source,
                cursor.key,
                limit
            ],
            entry,
        )?,
        Bound::NewerThan(cursor) => q.query_map(
            &format!(
                "SELECT {COLUMNS} FROM haex_message_history_no_sync \
                 WHERE vault_device_uuid = ?1 AND last_at >= ?2 AND ( \
                   last_at > ?3 OR (last_at = ?3 AND ( \
                     ?4 > ?5 OR (?4 = ?5 AND id > ?6)))) \
                 ORDER BY last_at ASC, id ASC LIMIT ?7"
            ),
            params![
                device,
                floor,
                cursor.at,
                SOURCE,
                cursor.source,
                cursor.key,
                limit
            ],
            entry,
        )?,
    };
    Ok(rows.into_iter().flatten().collect())
}

/// The toasts of `device` last shown from `since` to `until` (both included), newest first, at
/// most `limit`; none older than 30 days at `now`.
pub fn list_window(
    q: &mut impl Query,
    device: Uuid,
    now: i64,
    since: i64,
    until: i64,
    limit: u32,
) -> haex_crdt::Result<Vec<MessageHistoryEntry>> {
    let rows = q.query_map(
        &format!(
            "SELECT {COLUMNS} FROM haex_message_history_no_sync \
             WHERE vault_device_uuid = ?1 AND last_at >= ?2 AND last_at >= ?3 AND last_at <= ?4 \
             ORDER BY last_at DESC, id DESC LIMIT ?5"
        ),
        params![
            device.to_string(),
            now - MAX_AGE_MS,
            since,
            until,
            i64::from(limit)
        ],
        entry,
    )?;
    Ok(rows.into_iter().flatten().collect())
}

/// The time of the oldest toast of `device` that is still listed.
pub fn oldest(q: &mut impl Query, device: Uuid, now: i64) -> haex_crdt::Result<Option<i64>> {
    Ok(q.query_row(
        "SELECT MIN(last_at) FROM haex_message_history_no_sync \
             WHERE vault_device_uuid = ?1 AND last_at >= ?2",
        params![device.to_string(), now - MAX_AGE_MS],
        |r| r.get::<_, Option<i64>>(0),
    )?
    .flatten())
}

/// The entry of a row; `None` for a row of no known kind.
fn entry(r: &Row<'_>) -> haex_crdt::rusqlite::Result<Option<MessageHistoryEntry>> {
    let kind: String = r.get(1)?;
    let Some(kind) = MessageHistoryKind::parse(&kind) else {
        return Ok(None);
    };
    Ok(Some(MessageHistoryEntry {
        source: MessageHistorySource::Toast,
        key: r.get(0)?,
        kind,
        title: r.get(2)?,
        text: r.get(3)?,
        origin: r.get(4)?,
        first_at: Some(r.get(5)?),
        at: r.get(6)?,
        repeats: Some(r.get(7)?),
        level: None,
    }))
}

/// `text`, or its start with the cut mark when it is longer than [`MAX_TEXT`] bytes.
fn cut(text: &str) -> String {
    if text.len() <= MAX_TEXT {
        return text.to_owned();
    }
    let mut end = MAX_TEXT - CUT.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{CUT}", &text[..end])
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
