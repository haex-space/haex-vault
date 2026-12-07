use haex_crdt::rusqlite::params;

use crate::agent_host::protocol::limits::EVENT_VALIDITY_MS;
use crate::agent_host::protocol::seal::PeerKey;

use super::{to_i64, Store, StoreError, Tx};

/// The due rows in turns across streams (a session's events to one recipient, or one recipient's
/// results): the oldest of every stream first, then the second, and so on, each stream in its
/// own order (contracts/protocol.md, "Events"; FR-013).
pub(super) const DUE: &str = "\
    WITH ranked AS ( \
        SELECT session_id, seq, recipient, next_try_at, \
            ROW_NUMBER() OVER (PARTITION BY session_id, recipient ORDER BY seq) AS turn \
        FROM outbox WHERE next_try_at <= ?1), \
    selected AS ( \
        SELECT session_id, seq, recipient, turn, next_try_at FROM ranked \
        ORDER BY turn, next_try_at, session_id, recipient, seq LIMIT ?2) \
    SELECT outbox.session_id, outbox.seq, outbox.recipient, outbox.sealed, \
        outbox.expires_at, outbox.attempts, outbox.next_try_at \
    FROM selected JOIN outbox USING (session_id, seq, recipient) \
    ORDER BY selected.turn, selected.next_try_at, selected.session_id, selected.recipient, selected.seq";

impl Store {
    /// The relay did not take the message: it is tried again at `next_try_at`.
    pub fn outbox_retry(
        &self,
        session_id: &str,
        seq: u64,
        recipient: &PeerKey,
        next_try_at: i64,
    ) -> Result<(), StoreError> {
        self.transaction(|tx| tx.outbox_retry(session_id, seq, recipient, next_try_at))
    }

    /// When the next message is due, or `None` when the outbox is empty.
    pub fn outbox_next_try_at(&self) -> Result<Option<i64>, StoreError> {
        self.transaction(|tx| tx.outbox_next_try_at())
    }
}

impl Tx<'_> {
    pub fn outbox_retry(
        &self,
        session_id: &str,
        seq: u64,
        recipient: &PeerKey,
        next_try_at: i64,
    ) -> Result<(), StoreError> {
        self.tx.execute(
            "UPDATE outbox SET attempts = attempts + 1, next_try_at = ?4 \
             WHERE session_id = ?1 AND seq = ?2 AND recipient = ?3",
            params![session_id, to_i64(seq), recipient.0.as_slice(), next_try_at],
        )?;
        Ok(())
    }

    pub fn outbox_next_try_at(&self) -> Result<Option<i64>, StoreError> {
        Ok(self
            .tx
            .query_row("SELECT MIN(next_try_at) FROM outbox", [], |row| row.get(0))?)
    }

    pub(super) fn insert_outbox(
        &self,
        session_id: &str,
        seq: u64,
        recipient: &PeerKey,
        sealed: &[u8],
        now_ms: i64,
    ) -> Result<(), StoreError> {
        self.tx.execute(
            "INSERT INTO outbox (session_id, seq, recipient, sealed, expires_at, attempts, next_try_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![
                session_id,
                to_i64(seq),
                recipient.0.as_slice(),
                sealed,
                now_ms.saturating_add(EVENT_VALIDITY_MS),
                now_ms
            ],
        )?;
        Ok(())
    }
}
