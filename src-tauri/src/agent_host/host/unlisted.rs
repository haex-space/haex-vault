//! The log of senders that are not on the list (FR-009, FR-010): one counted row per sender, for
//! at most `UNLISTED_SENDERS_MAX` senders, and one shared row for every further one. Keys are free
//! to mint, so the bound is on the number of rows, not on what one sender sends.

use haex_crdt::rusqlite::params;

use super::store::{Store, StoreError, Tx};
use crate::agent_host::protocol::limits::UNLISTED_SENDERS_MAX;
use crate::agent_host::protocol::seal::PeerKey;

/// The `sender` of the shared row.
const SHARED: &[u8] = &[];

/// One row of the log of senders not on the list; `sender` is `None` for the shared row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlistedRow {
    pub sender: Option<PeerKey>,
    pub first_at: i64,
    pub last_at: i64,
    pub last_type: String,
    pub count: i64,
}

/// Counts a message of type `kind` from `sender`, who is not on the list, at `at`. Returns
/// whether the sender is to get its one `notAllowed` result now: the message is a command, the
/// sender has a row of its own, and it has had no result yet.
pub fn count(
    tx: &Tx<'_>,
    sender: &PeerKey,
    kind: &str,
    is_command: bool,
    at: i64,
) -> Result<bool, StoreError> {
    let key = &sender.0[..];
    if !bump(tx, key, kind, at)? {
        let own: i64 = tx.tx.query_row(
            "SELECT COUNT(*) FROM unlisted_senders WHERE sender != ?1",
            params![SHARED],
            |row| row.get(0),
        )?;
        if (own as usize) >= UNLISTED_SENDERS_MAX {
            if !bump(tx, SHARED, kind, at)? {
                insert(tx, SHARED, kind, at)?;
            }
            return Ok(false);
        }
        insert(tx, key, kind, at)?;
    }
    if !is_command {
        return Ok(false);
    }
    let answered = tx.tx.execute(
        "UPDATE unlisted_senders SET answered = 1 WHERE sender = ?1 AND answered = 0",
        params![key],
    )?;
    Ok(answered == 1)
}

fn insert(tx: &Tx<'_>, key: &[u8], kind: &str, at: i64) -> Result<(), StoreError> {
    tx.tx.execute(
        "INSERT INTO unlisted_senders (sender, first_at, last_at, last_type, count, answered) \
         VALUES (?1, ?2, ?2, ?3, 1, 0)",
        params![key, at, kind],
    )?;
    Ok(())
}

/// Counts up the row of `key`, if there is one.
fn bump(tx: &Tx<'_>, key: &[u8], kind: &str, at: i64) -> Result<bool, StoreError> {
    let changed = tx.tx.execute(
        "UPDATE unlisted_senders SET count = count + 1, last_at = MAX(last_at, ?2), last_type = ?3 \
         WHERE sender = ?1",
        params![key, at, kind],
    )?;
    Ok(changed == 1)
}

/// Every row, the senders' own in the order they came, the shared row last.
pub fn rows(store: &Store) -> Result<Vec<UnlistedRow>, StoreError> {
    store.transaction(|tx| {
        let mut statement = tx.tx.prepare(
            "SELECT sender, first_at, last_at, last_type, count FROM unlisted_senders \
             ORDER BY sender = ?1, rowid",
        )?;
        let found = statement.query_map(params![SHARED], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?;
        let mut rows = Vec::new();
        for row in found {
            let (sender, first_at, last_at, last_type, count) = row?;
            let sender = if sender.is_empty() {
                None
            } else {
                Some(PeerKey(sender.try_into().map_err(|_| {
                    StoreError::Corrupt("an unlisted sender is not a key")
                })?))
            };
            rows.push(UnlistedRow {
                sender,
                first_at,
                last_at,
                last_type,
                count,
            });
        }
        Ok(rows)
    })
}
