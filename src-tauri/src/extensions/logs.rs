//! The log of an extension (spec 017, US5, T086, contracts/bridge.md `extension_logging_*`, method
//! names as in the haex-vault 2.x (Legacy): an extension writes and reads only its own entries on this device;
//! haex-vault's settings read them with [`read`]. The entries stay on this device
//! (`extension_logs_no_sync`), at most [`MAX_ENTRIES`] per extension and device: the oldest go
//! first.

use std::collections::HashMap;

use haex_crdt::rusqlite::params;
use serde::Serialize;
use serde_json::{json, Value};
use ts_rs::TS;
use uuid::Uuid;

use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use crate::storage::query::Query;

pub const MODULE: &str = module_path!();

/// Entries kept per extension.
pub const MAX_ENTRIES: i64 = 5_000;
/// Bytes of one message.
pub const MAX_MESSAGE_BYTES: usize = 4 * 1024;
/// Bytes of the metadata of one entry, as JSON.
pub const MAX_METADATA_BYTES: usize = 16 * 1024;
/// Entries one read returns at most.
pub const MAX_READ: i64 = 500;

const LEVELS: [&str; 4] = ["debug", "info", "warn", "error"];

/// One entry as the settings and the extension read it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct LogEntry {
    #[ts(type = "number")]
    pub id: i64,
    /// The extension that wrote it (spec 117: the history lists the entries of every extension).
    pub extension_id: String,
    /// `debug`, `info`, `warn` or `error`.
    pub level: String,
    pub message: String,
    /// The JSON the extension gave, as text.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<String>,
    /// Milliseconds.
    #[ts(type = "number")]
    pub created_at: i64,
}

/// Which entries a read wants.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogQuery {
    /// Only this level.
    pub level: Option<String>,
    pub limit: i64,
    /// Skips the newest `offset` entries (the SDK's paging).
    pub offset: i64,
    /// Only entries older than this id (the settings' paging).
    pub before: Option<i64>,
}

fn invalid(message: &str) -> BridgeError {
    BridgeError::new(ExtensionErrorCode::Validation, message)
}

fn unavailable() -> BridgeError {
    BridgeError::new(ExtensionErrorCode::Database, "database unavailable")
}

/// A known level, or a validation error.
fn level_of(value: &str) -> Result<&'static str, BridgeError> {
    LEVELS
        .into_iter()
        .find(|level| *level == value)
        .ok_or_else(|| invalid("unknown level"))
}

/// The newest entries of `extension_id` on `device` that match `query`, newest first.
pub fn read(
    q: &mut impl Query,
    extension_id: Uuid,
    device: Uuid,
    query: &LogQuery,
) -> haex_crdt::Result<Vec<LogEntry>> {
    q.query_map(
        "SELECT id, extension_id, level, message, metadata, created_at FROM extension_logs_no_sync \
         WHERE extension_id = ?1 AND vault_device_uuid = ?2 \
         AND (?3 IS NULL OR level = ?3) AND (?4 IS NULL OR id < ?4) \
         ORDER BY id DESC LIMIT ?5 OFFSET ?6",
        params![
            extension_id.to_string(),
            device.to_string(),
            query.level,
            query.before,
            query.limit.clamp(0, MAX_READ),
            query.offset.max(0)
        ],
        entry,
    )
}

/// The entries of every extension on `device` written from `since_ms` to `until_ms` (both
/// included), newest first, at most `limit` (spec 117 research R6: the history reads them where
/// they are kept).
pub fn read_all(
    q: &mut impl Query,
    device: Uuid,
    since_ms: i64,
    until_ms: i64,
    limit: i64,
) -> haex_crdt::Result<Vec<LogEntry>> {
    q.query_map(
        "SELECT id, extension_id, level, message, metadata, created_at FROM extension_logs_no_sync \
         WHERE vault_device_uuid = ?1 AND created_at >= ?2 AND created_at <= ?3 \
         ORDER BY created_at DESC, id DESC LIMIT ?4",
        params![
            device.to_string(),
            since_ms,
            until_ms,
            limit.clamp(0, MAX_READ)
        ],
        entry,
    )
}

pub(crate) fn read_by_id(
    q: &mut impl Query,
    device: Uuid,
    id: i64,
) -> haex_crdt::Result<Vec<LogEntry>> {
    q.query_map(
        "SELECT id, extension_id, level, message, metadata, created_at FROM extension_logs_no_sync \
         WHERE vault_device_uuid = ?1 AND id = ?2 LIMIT 1",
        params![device.to_string(), id],
        entry,
    )
}

/// The entries of every extension on `device` beyond the position `(created_at, id)`: before it,
/// newest first, or after it, oldest first, at most `limit` (spec 117: the history pages through
/// them in its own order).
pub fn read_beyond(
    q: &mut impl Query,
    device: Uuid,
    from: (i64, i64),
    newest_first: bool,
    limit: i64,
) -> haex_crdt::Result<Vec<LogEntry>> {
    let sql = if newest_first {
        "SELECT id, extension_id, level, message, metadata, created_at FROM extension_logs_no_sync \
         WHERE vault_device_uuid = ?1 AND (created_at, id) < (?2, ?3) \
         ORDER BY created_at DESC, id DESC LIMIT ?4"
    } else {
        "SELECT id, extension_id, level, message, metadata, created_at FROM extension_logs_no_sync \
         WHERE vault_device_uuid = ?1 AND (created_at, id) > (?2, ?3) \
         ORDER BY created_at ASC, id ASC LIMIT ?4"
    };
    q.query_map(
        sql,
        params![device.to_string(), from.0, from.1, limit.clamp(0, MAX_READ)],
        entry,
    )
}

/// The time of the oldest entry of any extension on `device`.
pub fn oldest(q: &mut impl Query, device: Uuid) -> haex_crdt::Result<Option<i64>> {
    Ok(q.query_row(
        "SELECT MIN(created_at) FROM extension_logs_no_sync WHERE vault_device_uuid = ?1",
        params![device.to_string()],
        |r| r.get::<_, Option<i64>>(0),
    )?
    .flatten())
}

/// The name haex-vault shows for every extension, installed or in development, by id.
pub fn names(q: &mut impl Query) -> haex_crdt::Result<HashMap<String, String>> {
    let rows = q.query_map(
        "SELECT id, COALESCE(display_name, name) FROM extensions \
         UNION ALL SELECT id, COALESCE(display_name, name) FROM dev_extensions_no_sync",
        params![],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    Ok(rows.into_iter().collect())
}

fn entry(r: &haex_crdt::rusqlite::Row<'_>) -> haex_crdt::rusqlite::Result<LogEntry> {
    Ok(LogEntry {
        id: r.get(0)?,
        extension_id: r.get(1)?,
        level: r.get(2)?,
        message: r.get(3)?,
        metadata: r.get(4)?,
        created_at: r.get(5)?,
    })
}

/// `{level, message, metadata?}`: adds an entry for the caller on this device.
pub fn write(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let level = level_of(
        params
            .get("level")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("level must be a string"))?,
    )?;
    let message = params
        .get("message")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("message must be a string"))?
        .to_owned();
    if message.len() > MAX_MESSAGE_BYTES {
        return Err(BridgeError::new(
            ExtensionErrorCode::LimitExceeded,
            "message too long",
        ));
    }
    let metadata = match params.get("metadata") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.to_string()),
    };
    if metadata
        .as_ref()
        .is_some_and(|m| m.len() > MAX_METADATA_BYTES)
    {
        return Err(BridgeError::new(
            ExtensionErrorCode::LimitExceeded,
            "metadata too large",
        ));
    }
    let ext = ctx.session.extension_id.to_string();
    let device = ctx.device.to_string();
    ctx.db
        .write_blocking(move |tx| {
            // The time is taken inside the write, so the order of the ids is the order of the times
            // (spec 117 research R7: the history reads new entries after a time).
            let now = crate::passwords::clock::unix_millis(std::time::SystemTime::now());
            tx.execute(
                "INSERT INTO extension_logs_no_sync \
                 (extension_id, vault_device_uuid, level, message, metadata, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![ext, device, level, message, metadata, now],
            )?;
            // The ring buffer of this extension on this device: everything behind its newest
            // MAX_ENTRIES goes. Rows of another device id (a copied vault file) stay.
            tx.execute(
                "DELETE FROM extension_logs_no_sync \
                 WHERE extension_id = ?1 AND vault_device_uuid = ?2 AND id <= \
                 (SELECT id FROM extension_logs_no_sync \
                  WHERE extension_id = ?1 AND vault_device_uuid = ?2 \
                  ORDER BY id DESC LIMIT 1 OFFSET ?3)",
                params![ext, device, MAX_ENTRIES],
            )?;
            Ok(())
        })
        .map_err(|_| unavailable())?;
    crate::message_history::notify::appended();
    Ok(Value::Null)
}

/// `{level?, limit?, offset?}`: the caller's own entries on this device, newest first.
pub fn read_own(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let level = match params.get("level") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            level_of(
                value
                    .as_str()
                    .ok_or_else(|| invalid("level must be a string"))?,
            )?
            .to_owned(),
        ),
    };
    let number = |name: &str, default: i64| match params.get(name) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value
            .as_i64()
            .filter(|n| *n >= 0)
            .ok_or_else(|| invalid("limit and offset must be whole numbers")),
    };
    let query = LogQuery {
        level,
        limit: number("limit", 100)?,
        offset: number("offset", 0)?,
        before: None,
    };
    let (ext, device) = (ctx.session.extension_id, ctx.device);
    let entries = ctx
        .db
        .read_blocking(move |q| read(q, ext, device, &query))
        .map_err(|_| unavailable())?;
    Ok(json!(entries))
}

#[cfg(test)]
#[path = "logs_tests.rs"]
mod tests;
