//! The `sessions` table (data-model.md): one row per session, read for `list` and written when a
//! session is created or changes state. The events of a session are in `events` (see `store.rs`).

use haex_crdt::rusqlite::{params, OptionalExtension, Row};

use super::store::{StoreError, Tx};

/// The description of a session (FR-011) as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub id: String,
    pub title: String,
    pub agent: String,
    pub project: String,
    pub branch: Option<String>,
    /// `host`, `vscode` or `cli`.
    pub origin: String,
    /// 1 to 3.
    pub level: u8,
    /// `running`, `waiting`, `done` or `error`.
    pub state: String,
    pub state_reason: Option<String>,
    pub parent_id: Option<String>,
    pub created_at: i64,
    pub ended_at: Option<i64>,
}

const COLUMNS: &str = "id, title, agent, project, branch, origin, level, state, state_reason, \
                       parent_id, created_at, ended_at";

fn read_row(row: &Row<'_>) -> haex_crdt::rusqlite::Result<SessionRow> {
    Ok(SessionRow {
        id: row.get(0)?,
        title: row.get(1)?,
        agent: row.get(2)?,
        project: row.get(3)?,
        branch: row.get(4)?,
        origin: row.get(5)?,
        level: u8::try_from(row.get::<_, i64>(6)?).unwrap_or(0),
        state: row.get(7)?,
        state_reason: row.get(8)?,
        parent_id: row.get(9)?,
        created_at: row.get(10)?,
        ended_at: row.get(11)?,
    })
}

impl Tx<'_> {
    pub fn insert_session(&self, session: &SessionRow) -> Result<(), StoreError> {
        self.tx.execute(
            &format!(
                "INSERT INTO sessions ({COLUMNS}) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
            ),
            params![
                session.id,
                session.title,
                session.agent,
                session.project,
                session.branch,
                session.origin,
                i64::from(session.level),
                session.state,
                session.state_reason,
                session.parent_id,
                session.created_at,
                session.ended_at,
            ],
        )?;
        Ok(())
    }

    pub fn session(&self, id: &str) -> Result<Option<SessionRow>, StoreError> {
        Ok(self
            .tx
            .query_row(
                &format!("SELECT {COLUMNS} FROM sessions WHERE id = ?1"),
                params![id],
                read_row,
            )
            .optional()?)
    }

    /// Sets the state of a session; `ended_at` is set for a final state and kept otherwise.
    pub fn set_session_state(
        &self,
        id: &str,
        state: &str,
        reason: Option<&str>,
        ended_at: Option<i64>,
    ) -> Result<(), StoreError> {
        let changed = self.tx.execute(
            "UPDATE sessions SET state = ?2, state_reason = ?3, ended_at = COALESCE(?4, ended_at) \
             WHERE id = ?1",
            params![id, state, reason, ended_at],
        )?;
        if changed == 1 {
            Ok(())
        } else {
            Err(StoreError::Corrupt("a session to update does not exist"))
        }
    }

    /// Sets the parent of a session that has none; whether it did.
    pub fn set_parent(&self, id: &str, parent_id: &str) -> Result<bool, StoreError> {
        let changed = self.tx.execute(
            "UPDATE sessions SET parent_id = ?2 WHERE id = ?1 AND parent_id IS NULL",
            params![id, parent_id],
        )?;
        Ok(changed == 1)
    }

    /// The ids of the sessions that have not ended, in the order `(created_at, id)`.
    pub fn unfinished_sessions(&self) -> Result<Vec<String>, StoreError> {
        let mut statement = self.tx.prepare(
            "SELECT id FROM sessions WHERE state NOT IN ('done', 'error') ORDER BY created_at, id",
        )?;
        let ids = statement.query_map([], |row| row.get(0))?;
        Ok(ids.collect::<Result<_, _>>()?)
    }

    /// Up to `limit` sessions after the cursor in the stable order `(created_at, id)`.
    pub fn sessions_after(
        &self,
        after: Option<(i64, &str)>,
        limit: u32,
    ) -> Result<Vec<SessionRow>, StoreError> {
        let (created_at, id) = after.unwrap_or((i64::MIN, ""));
        let mut statement = self.tx.prepare(&format!(
            "SELECT {COLUMNS} FROM sessions WHERE (created_at, id) > (?1, ?2) \
             ORDER BY created_at, id LIMIT ?3"
        ))?;
        let rows = statement.query_map(params![created_at, id, limit], read_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}
