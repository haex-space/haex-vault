//! The work of one transaction of the transcript store: every read and write as a method of [`Tx`].

use super::{
    from_i64, peer_key, to_i64, EventSealer, LogRow, OutboxRow, Pruned, ResultSealer, StoreError,
    StoredEvent, StoredResult, META_SKEW_TOLERANCE, META_TIME_HIGH_WATER, READ_ONLY_COMMANDS,
    RETENTION_MS,
};
use crate::agent_host::protocol::seal::PeerKey;
use haex_crdt::rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use serde_json::Value;

/// The work of one transaction. Everything the store does is a method here, so that a caller can
/// put several of them in one [`Store::transaction`].
pub struct Tx<'a> {
    pub(in super::super) tx: Transaction<'a>,
}

impl Tx<'_> {
    pub fn skew_tolerance_ms(&self) -> Result<i64, StoreError> {
        meta(&self.tx, META_SKEW_TOLERANCE)?.ok_or(StoreError::Corrupt("skew_tolerance_ms"))
    }

    pub fn time_high_water_ms(&self) -> Result<i64, StoreError> {
        meta(&self.tx, META_TIME_HIGH_WATER)?.ok_or(StoreError::Corrupt("time_high_water_ms"))
    }

    pub fn raise_time(&self, now_ms: i64) -> Result<i64, StoreError> {
        let mark = self.time_high_water_ms()?.max(now_ms);
        set_meta(&self.tx, META_TIME_HIGH_WATER, mark)?;
        // A nonce is needed only while its command could still be accepted: until its expiry plus
        // the tolerance is behind the mark, which never goes back.
        let tolerance = self.skew_tolerance_ms()?;
        let nonce_cutoff = mark.saturating_sub(tolerance);
        self.tx.execute(
            "DELETE FROM nonces WHERE expires_at < ?1",
            params![nonce_cutoff],
        )?;
        Ok(mark)
    }

    pub fn prune(&self) -> Result<Pruned, StoreError> {
        let cutoff = self.time_high_water_ms()?.saturating_sub(RETENTION_MS);
        let results = self
            .tx
            .execute("DELETE FROM results WHERE created_at < ?1", params![cutoff])?;
        let log_rows = self.tx.execute(
            "DELETE FROM command_log WHERE at < ?1 AND (outcome = 'ignored' \
             OR (type IN (?2, ?3, ?4, ?5) \
             AND (outcome = 'accepted' OR (type = 'output' AND outcome = 'refused'))))",
            params![
                cutoff,
                READ_ONLY_COMMANDS[0],
                READ_ONLY_COMMANDS[1],
                READ_ONLY_COMMANDS[2],
                READ_ONLY_COMMANDS[3]
            ],
        )?;
        Ok(Pruned { results, log_rows })
    }

    pub fn append_event(
        &self,
        session_id: &str,
        kind: &str,
        body: &Value,
        now_ms: i64,
        recipients: &[PeerKey],
        seal: &mut EventSealer<'_>,
    ) -> Result<u64, StoreError> {
        let seq = self.next_event_seq(session_id)?;
        self.tx.execute(
            "INSERT INTO events (session_id, seq, type, body, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, to_i64(seq), kind, serde_json::to_string(body)?, now_ms],
        )?;
        for recipient in recipients {
            let sealed = seal(seq, recipient).map_err(StoreError::Seal)?;
            self.insert_outbox(session_id, seq, recipient, &sealed, now_ms)?;
        }
        Ok(seq)
    }

    pub fn append_result(
        &self,
        recipient: &PeerKey,
        command_type: &str,
        body: &Value,
        now_ms: i64,
        seal: &mut ResultSealer<'_>,
    ) -> Result<u64, StoreError> {
        let seq = self.next_result_seq(recipient)?;
        let retained = retained_result_body(command_type, body);
        self.tx.execute(
            "INSERT INTO results (recipient, seq, command_type, body, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![recipient.0.as_slice(), to_i64(seq), command_type, serde_json::to_string(&retained)?, now_ms],
        )?;
        let sealed = seal(seq).map_err(StoreError::Seal)?;
        self.insert_outbox("", seq, recipient, &sealed, now_ms)?;
        Ok(seq)
    }

    pub fn events_after(
        &self,
        session_id: &str,
        after: u64,
        limit: u32,
    ) -> Result<Vec<StoredEvent>, StoreError> {
        let mut statement = self.tx.prepare(
            "SELECT seq, type, body, created_at FROM events \
             WHERE session_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
        )?;
        let rows = statement.query_map(params![session_id, to_i64(after), limit], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get(1)?,
                row.get::<_, String>(2)?,
                row.get(3)?,
            ))
        })?;
        rows.map(|row| {
            let (seq, kind, body, created_at) = row?;
            Ok(StoredEvent {
                seq: from_i64(seq)?,
                kind,
                body: serde_json::from_str(&body)?,
                created_at,
            })
        })
        .collect()
    }

    /// The number of the first `input` or `answered` event of the session above `after` that
    /// another than `by` gave (contracts/protocol.md, "Outdated instructions"), if there is one.
    pub fn first_input_after(
        &self,
        session_id: &str,
        after: u64,
        by: &str,
    ) -> Result<Option<u64>, StoreError> {
        let first: Option<i64> = self.tx.query_row(
            "SELECT MIN(seq) FROM events WHERE session_id = ?1 AND seq > ?2 \
             AND type IN ('input', 'answered') AND json_extract(body, '$.by') IS NOT ?3",
            params![session_id, to_i64(after), by],
            |row| row.get(0),
        )?;
        first.map(from_i64).transpose()
    }

    pub fn latest_seq(&self, session_id: &str) -> Result<u64, StoreError> {
        let last: Option<i64> = self
            .tx
            .query_row(
                "SELECT MAX(seq) FROM events WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        last.map_or(Ok(0), from_i64)
    }

    pub fn results_after(
        &self,
        recipient: &PeerKey,
        after: u64,
        limit: u32,
    ) -> Result<Vec<StoredResult>, StoreError> {
        let mut statement = self.tx.prepare(
            "SELECT seq, command_type, body, created_at FROM results \
             WHERE recipient = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
        )?;
        let rows = statement.query_map(
            params![recipient.0.as_slice(), to_i64(after), limit],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get(1)?,
                    row.get::<_, String>(2)?,
                    row.get(3)?,
                ))
            },
        )?;
        rows.map(|row| {
            let (seq, command_type, body, created_at) = row?;
            Ok(StoredResult {
                seq: from_i64(seq)?,
                command_type,
                body: serde_json::from_str(&body)?,
                created_at,
            })
        })
        .collect()
    }

    pub fn record_nonce(
        &self,
        sender: &PeerKey,
        nonce: &str,
        expires_at: i64,
    ) -> Result<bool, StoreError> {
        let inserted = self.tx.execute(
            "INSERT OR IGNORE INTO nonces (sender, nonce, expires_at) VALUES (?1, ?2, ?3)",
            params![sender.0.as_slice(), nonce, expires_at],
        )?;
        Ok(inserted == 1)
    }

    pub fn contains_nonce(&self, sender: &PeerKey, nonce: &str) -> Result<bool, StoreError> {
        self.tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM nonces WHERE sender = ?1 AND nonce = ?2)",
                params![sender.0.as_slice(), nonce],
                |row| row.get(0),
            )
            .map_err(StoreError::from)
    }

    /// Notes that a copy of the command with this nonce was refused `replay`; `false` when one
    /// was already, so that a later copy gets no result and no log row of its own.
    pub fn note_replay(&self, sender: &PeerKey, nonce: &str) -> Result<bool, StoreError> {
        let changed = self.tx.execute(
            "UPDATE nonces SET replayed = 1 WHERE sender = ?1 AND nonce = ?2 AND replayed = 0",
            params![sender.0.as_slice(), nonce],
        )?;
        Ok(changed == 1)
    }

    /// Runs handler work in a savepoint, rolling back its writes when `keep` rejects the reply.
    pub fn handler_savepoint<R>(
        &self,
        work: impl FnOnce() -> Result<R, StoreError>,
        keep: impl FnOnce(&R) -> bool,
    ) -> Result<R, StoreError> {
        self.tx.execute_batch("SAVEPOINT agent_host_handler")?;
        let value = work()?;
        if !keep(&value) {
            self.tx
                .execute_batch("ROLLBACK TO agent_host_handler; RELEASE agent_host_handler")?;
        } else {
            self.tx.execute_batch("RELEASE agent_host_handler")?;
        }
        Ok(value)
    }

    pub fn log_command(
        &self,
        at: i64,
        sender: &PeerKey,
        session_id: Option<&str>,
        kind: &str,
        outcome: &str,
        reason: Option<&str>,
    ) -> Result<i64, StoreError> {
        self.tx.execute(
            "INSERT INTO command_log (at, sender, session_id, type, outcome, reason) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![at, sender.0.as_slice(), session_id, kind, outcome, reason],
        )?;
        Ok(self.tx.last_insert_rowid())
    }

    pub fn command_log(&self) -> Result<Vec<LogRow>, StoreError> {
        let mut statement = self.tx.prepare(
            "SELECT id, at, sender, session_id, type, outcome, reason FROM command_log ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Vec<u8>>(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })?;
        rows.map(|row| {
            let (id, at, sender, session_id, kind, outcome, reason) = row?;
            Ok(LogRow {
                id,
                at,
                sender: peer_key(sender)?,
                session_id,
                kind,
                outcome,
                reason,
            })
        })
        .collect()
    }

    pub fn outbox_due(&self, now_ms: i64, limit: u32) -> Result<Vec<OutboxRow>, StoreError> {
        let mut statement = self.tx.prepare(super::outbox::DUE)?;
        let rows = statement.query_map(params![now_ms, limit], outbox_columns)?;
        rows.map(|row| {
            let (session_id, seq, recipient, sealed, expires_at, attempts, next_try_at) = row?;
            Ok(OutboxRow {
                session_id,
                seq: from_i64(seq)?,
                recipient: peer_key(recipient)?,
                sealed,
                expires_at,
                attempts: u32::try_from(attempts).map_err(|_| StoreError::Corrupt("attempts"))?,
                next_try_at,
            })
        })
        .collect()
    }

    pub fn outbox_done(
        &self,
        session_id: &str,
        seq: u64,
        recipient: &PeerKey,
    ) -> Result<(), StoreError> {
        self.tx.execute(
            "DELETE FROM outbox WHERE session_id = ?1 AND seq = ?2 AND recipient = ?3",
            params![session_id, to_i64(seq), recipient.0.as_slice()],
        )?;
        Ok(())
    }

    pub(super) fn next_event_seq(&self, session_id: &str) -> Result<u64, StoreError> {
        let next: Option<i64> = self
            .tx
            .query_row(
                "SELECT next_seq FROM event_streams WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;
        let seq = next.map_or(Ok(1), from_i64)?;
        self.tx.execute(
            "INSERT INTO event_streams (session_id, next_seq) VALUES (?1, ?2) \
             ON CONFLICT(session_id) DO UPDATE SET next_seq = excluded.next_seq",
            params![session_id, to_i64(seq + 1)],
        )?;
        Ok(seq)
    }

    pub(super) fn next_result_seq(&self, recipient: &PeerKey) -> Result<u64, StoreError> {
        let next: Option<i64> = self
            .tx
            .query_row(
                "SELECT next_seq FROM result_streams WHERE recipient = ?1",
                params![recipient.0.as_slice()],
                |row| row.get(0),
            )
            .optional()?;
        let seq = next.map_or(Ok(1), from_i64)?;
        self.tx.execute(
            "INSERT INTO result_streams (recipient, next_seq) VALUES (?1, ?2) \
             ON CONFLICT(recipient) DO UPDATE SET next_seq = excluded.next_seq",
            params![recipient.0.as_slice(), to_i64(seq + 1)],
        )?;
        Ok(seq)
    }
}

pub(super) type OutboxColumns = (String, i64, Vec<u8>, Vec<u8>, i64, i64, i64);

pub(super) fn outbox_columns(row: &Row<'_>) -> haex_crdt::rusqlite::Result<OutboxColumns> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
    ))
}

/// What of a result's body the store retains: all of it, except for the commands that only read,
/// whose page is fetched again with a fresh nonce. Of those it keeps the outcome, the reason and
/// the cursor (data-model.md).
pub(super) fn retained_result_body(command_type: &str, body: &Value) -> Value {
    if !READ_ONLY_COMMANDS.contains(&command_type) {
        return body.clone();
    }
    let mut kept = serde_json::Map::new();
    for field in ["of", "outcome", "reason"] {
        if let Some(value) = body.get(field) {
            kept.insert(field.to_owned(), value.clone());
        }
    }
    let data = body.get("data");
    let cursor = ["nextCursor", "nextAfter"]
        .into_iter()
        .find_map(|name| data.and_then(|d| d.get(name)).map(|v| (name, v.clone())));
    if let Some((name, value)) = cursor {
        kept.insert("data".to_owned(), serde_json::json!({ name: value }));
    }
    Value::Object(kept)
}

pub(super) fn meta(conn: &Connection, key: &str) -> Result<Option<i64>, StoreError> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()?;
    value
        .map(|text| text.parse().map_err(|_| StoreError::Corrupt("meta value")))
        .transpose()
}

pub(super) fn set_meta(conn: &Connection, key: &str, value: i64) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value.to_string()],
    )?;
    Ok(())
}
