//! The `requests` and `outputs` tables (data-model.md): the state of each question or approval,
//! and content stored whole because an event carries only a bounded preview of it.

use haex_crdt::rusqlite::{params, OptionalExtension};

use super::store::{to_i64, StoreError, Tx};
use crate::agent_host::protocol::seal::PeerKey;

/// The state of a request (data-model.md, "Request").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestState {
    Open,
    Answered,
    Closed,
}

impl RequestState {
    fn parse(text: &str) -> Result<Self, StoreError> {
        match text {
            "open" => Ok(Self::Open),
            "answered" => Ok(Self::Answered),
            "closed" => Ok(Self::Closed),
            _ => Err(StoreError::Corrupt("a request has an unknown state")),
        }
    }
}

impl Tx<'_> {
    /// Records a request as `open`; `false` when the session already has one with this id.
    pub fn insert_request(
        &self,
        session_id: &str,
        request_id: &str,
        kind: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        let inserted = self.tx.execute(
            "INSERT OR IGNORE INTO requests (session_id, request_id, kind, state, opened_at) \
             VALUES (?1, ?2, ?3, 'open', ?4)",
            params![session_id, request_id, kind, now],
        )?;
        Ok(inserted == 1)
    }

    /// The state of a request of the session, or `None` when it has none with this id.
    pub fn request_state(
        &self,
        session_id: &str,
        request_id: &str,
    ) -> Result<Option<RequestState>, StoreError> {
        let state: Option<String> = self
            .tx
            .query_row(
                "SELECT state FROM requests WHERE session_id = ?1 AND request_id = ?2",
                params![session_id, request_id],
                |row| row.get(0),
            )
            .optional()?;
        state.as_deref().map(RequestState::parse).transpose()
    }

    /// Marks an open request answered by `by`; `false` when it was not open.
    pub fn answer_request(
        &self,
        session_id: &str,
        request_id: &str,
        by: &PeerKey,
        now: i64,
    ) -> Result<bool, StoreError> {
        let changed = self.tx.execute(
            "UPDATE requests SET state = 'answered', answered_by = ?3, closed_at = ?4 \
             WHERE session_id = ?1 AND request_id = ?2 AND state = 'open'",
            params![session_id, request_id, by.0.as_slice(), now],
        )?;
        Ok(changed == 1)
    }

    /// Closes every open request of the session with `reason`; their ids, in the order they
    /// were opened.
    pub fn close_requests(
        &self,
        session_id: &str,
        reason: &str,
        now: i64,
    ) -> Result<Vec<String>, StoreError> {
        let mut statement = self.tx.prepare(
            "SELECT request_id FROM requests WHERE session_id = ?1 AND state = 'open' \
             ORDER BY opened_at, rowid",
        )?;
        let ids = statement
            .query_map(params![session_id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        self.tx.execute(
            "UPDATE requests SET state = 'closed', closed_at = ?2, closed_reason = ?3 \
             WHERE session_id = ?1 AND state = 'open'",
            params![session_id, now, reason],
        )?;
        Ok(ids)
    }

    /// Closes an answered request whose answer never reached the agent; `false` when it was not
    /// answered.
    pub fn close_answered_request(
        &self,
        session_id: &str,
        request_id: &str,
        reason: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        let changed = self.tx.execute(
            "UPDATE requests SET state = 'closed', closed_at = ?3, closed_reason = ?4 \
             WHERE session_id = ?1 AND request_id = ?2 AND state = 'answered'",
            params![session_id, request_id, now, reason],
        )?;
        Ok(changed == 1)
    }

    /// How many requests of the session are open.
    pub fn open_requests(&self, session_id: &str) -> Result<u64, StoreError> {
        let count: i64 = self.tx.query_row(
            "SELECT COUNT(*) FROM requests WHERE session_id = ?1 AND state = 'open'",
            params![session_id],
            |row| row.get(0),
        )?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    /// Stores content whole under an id of the session.
    pub fn insert_output(
        &self,
        session_id: &str,
        output_id: &str,
        kind: &str,
        data: &[u8],
    ) -> Result<(), StoreError> {
        self.tx.execute(
            "INSERT INTO outputs (session_id, output_id, kind, data) VALUES (?1, ?2, ?3, ?4)",
            params![session_id, output_id, kind, data],
        )?;
        Ok(())
    }

    /// Up to `length` bytes of a stored output from `offset`, and its whole size; `None` when the
    /// session has no output with this id. Only the asked part of the blob is read.
    pub fn output_chunk(
        &self,
        session_id: &str,
        output_id: &str,
        offset: u64,
        length: u32,
    ) -> Result<Option<(Vec<u8>, u64)>, StoreError> {
        let found: Option<(Vec<u8>, i64)> = self
            .tx
            .query_row(
                // `substr` counts from 1; past the end it gives an empty blob.
                "SELECT substr(data, ?3 + 1, ?4), length(data) FROM outputs \
                 WHERE session_id = ?1 AND output_id = ?2",
                params![session_id, output_id, to_i64(offset), i64::from(length)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(found.map(|(bytes, size)| (bytes, u64::try_from(size).unwrap_or(0))))
    }

    /// How many sessions are not in a final state.
    pub fn active_sessions(&self) -> Result<u64, StoreError> {
        let count: i64 = self.tx.query_row(
            "SELECT COUNT(*) FROM sessions WHERE state IN ('running', 'waiting')",
            [],
            |row| row.get(0),
        )?;
        Ok(u64::try_from(count).unwrap_or(0))
    }
}
