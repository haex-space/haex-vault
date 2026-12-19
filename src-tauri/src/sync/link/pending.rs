//! `pending_links_no_sync`: a link that has begun and not finished, kept so
//! that a restart can finish it without the used-up code (data-model.md,
//! contracts/sync-protocol.md). Device-local, never synchronized.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use zeroize::Zeroizing;

use crate::storage::query::Query;

/// A pending record older than this without completing is dropped (R20).
pub const MAX_AGE_MS: i64 = 24 * 60 * 60 * 1000;

/// Where a link stands on this side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Transferring,
    AwaitingPublication,
    Completed,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Transferring => "transferring",
            State::AwaitingPublication => "awaiting_publication",
            State::Completed => "completed",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "transferring" => Some(State::Transferring),
            "awaiting_publication" => Some(State::AwaitingPublication),
            "completed" => Some(State::Completed),
            _ => None,
        }
    }
}

/// A row of `pending_links_no_sync`. Its `Debug` form leaves the resume secret out.
#[derive(Clone, PartialEq, Eq)]
pub struct Pending {
    pub link_id: [u8; 32],
    pub peer_device: [u8; 32],
    pub list_hash: [u8; 32],
    pub list_payload: Vec<u8>,
    pub list_signature: [u8; 64],
    /// `main` when the new device becomes a main device.
    pub as_main: bool,
    pub resume_secret: Zeroizing<[u8; 32]>,
    pub state: State,
    pub created_at: i64,
    /// The name the new device gave itself, so a paused link can be shown and cancelled by name
    /// after a restart (spec 106); `None` on records from before.
    pub peer_name: Option<String>,
    /// The total of the first plan, in the size the pages are filled by (spec 106).
    pub plan_total: Option<u64>,
    /// Bytes sent across all attempts of this link; only ever grows (spec 106).
    pub plan_done: Option<u64>,
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pending")
            .field("link_id", &self.link_id)
            .field("peer_device", &self.peer_device)
            .field("list_hash", &self.list_hash)
            .field("as_main", &self.as_main)
            .field("state", &self.state)
            .field("created_at", &self.created_at)
            .field("peer_name", &self.peer_name)
            .field("plan_total", &self.plan_total)
            .field("plan_done", &self.plan_done)
            .field("resume_secret", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// Stores `pending`, replacing a record with the same link id.
pub fn store(tx: &mut CrdtTransaction<'_>, pending: &Pending) -> haex_crdt::Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO pending_links_no_sync \
           (link_id, peer_device_pubkey, new_list_hash, new_list_payload, new_list_signature, \
            role, resume_secret, state, created_at, peer_name, plan_total, plan_done) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            pending.link_id.as_slice(),
            pending.peer_device.as_slice(),
            pending.list_hash.as_slice(),
            pending.list_payload,
            pending.list_signature.as_slice(),
            if pending.as_main { "main" } else { "linked" },
            pending.resume_secret.as_slice(),
            pending.state.as_str(),
            pending.created_at,
            pending.peer_name,
            pending.plan_total.map(to_sql),
            pending.plan_done.map(to_sql),
        ],
    )?;
    Ok(())
}

/// Moves a record to `state`.
pub fn set_state(
    tx: &mut CrdtTransaction<'_>,
    link_id: &[u8; 32],
    state: State,
) -> haex_crdt::Result<()> {
    tx.execute(
        "UPDATE pending_links_no_sync SET state = ?2 WHERE link_id = ?1",
        params![link_id.as_slice(), state.as_str()],
    )?;
    Ok(())
}

/// Deletes a record; the link finished or was cancelled.
pub fn delete(tx: &mut CrdtTransaction<'_>, link_id: &[u8; 32]) -> haex_crdt::Result<()> {
    tx.execute(
        "DELETE FROM pending_links_no_sync WHERE link_id = ?1",
        params![link_id.as_slice()],
    )?;
    Ok(())
}

/// Deletes every record created before `now_ms - MAX_AGE_MS`.
pub fn delete_stale(tx: &mut CrdtTransaction<'_>, now_ms: i64) -> haex_crdt::Result<usize> {
    tx.execute(
        "DELETE FROM pending_links_no_sync WHERE created_at < ?1",
        params![now_ms.saturating_sub(MAX_AGE_MS)],
    )
}

/// Every stored record.
pub fn load_all(q: &mut impl Query) -> haex_crdt::Result<Vec<Pending>> {
    load(q, "1 = 1", &[])
}

/// The records of links that are paused: still `transferring` and created at most [`MAX_AGE_MS`]
/// before `now_ms`. The main device reads them to show and cancel them; a live link is also
/// `transferring`, and the caller leaves out the one its running slot names.
pub fn load_paused(q: &mut impl Query, now_ms: i64) -> haex_crdt::Result<Vec<Pending>> {
    load(
        q,
        "state = 'transferring' AND created_at >= ?1",
        &[&now_ms.saturating_sub(MAX_AGE_MS)],
    )
}

/// Sets the total of the first plan of `link_id`.
pub fn set_plan_total(
    tx: &mut CrdtTransaction<'_>,
    link_id: &[u8; 32],
    total: u64,
) -> haex_crdt::Result<()> {
    let updated = tx.execute(
        "UPDATE pending_links_no_sync SET plan_total = ?2 WHERE link_id = ?1",
        params![link_id.as_slice(), to_sql(total)],
    )?;
    if updated == 0 {
        return Err(haex_crdt::Error::consumer("pending link: missing record"));
    }
    Ok(())
}

/// Sets how many bytes were sent in all attempts of `link_id`; a smaller value than the stored
/// one changes nothing, so the progress of a link never goes back.
pub fn set_plan_done(
    tx: &mut CrdtTransaction<'_>,
    link_id: &[u8; 32],
    done: u64,
) -> haex_crdt::Result<()> {
    tx.execute(
        "UPDATE pending_links_no_sync SET plan_done = ?2 \
         WHERE link_id = ?1 AND (plan_done IS NULL OR plan_done < ?2)",
        params![link_id.as_slice(), to_sql(done)],
    )?;
    Ok(())
}

/// A byte count as SQLite stores it; a count above `i64::MAX` cannot be a size of data.
fn to_sql(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn from_sql(value: Option<i64>) -> Option<u64> {
    value.and_then(|v| u64::try_from(v).ok())
}

type Row = (
    Vec<u8>,
    Vec<u8>,
    Vec<u8>,
    Vec<u8>,
    Vec<u8>,
    String,
    Vec<u8>,
    String,
    i64,
    Option<String>,
    Option<i64>,
    Option<i64>,
);

/// The records matching `condition`, oldest first.
fn load(
    q: &mut impl Query,
    condition: &str,
    args: &[&dyn haex_crdt::rusqlite::ToSql],
) -> haex_crdt::Result<Vec<Pending>> {
    let rows: Vec<Row> = q.query_map(
        &format!(
            "SELECT link_id, peer_device_pubkey, new_list_hash, new_list_payload, \
                    new_list_signature, role, resume_secret, state, created_at, \
                    peer_name, plan_total, plan_done \
             FROM pending_links_no_sync WHERE {condition} ORDER BY created_at"
        ),
        args,
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
                r.get(10)?,
                r.get(11)?,
            ))
        },
    )?;
    rows.into_iter()
        .map(
            |(
                link_id,
                peer,
                hash,
                payload,
                signature,
                role,
                secret,
                state,
                created_at,
                peer_name,
                plan_total,
                plan_done,
            )| {
                let bad = |what: &str| haex_crdt::Error::consumer(format!("pending link: {what}"));
                Ok(Pending {
                    link_id: link_id.try_into().map_err(|_| bad("link_id"))?,
                    peer_device: peer.try_into().map_err(|_| bad("peer"))?,
                    list_hash: hash.try_into().map_err(|_| bad("list hash"))?,
                    list_payload: payload,
                    list_signature: signature.try_into().map_err(|_| bad("signature"))?,
                    as_main: role == "main",
                    resume_secret: Zeroizing::new(
                        secret.try_into().map_err(|_| bad("secret"))?,
                    ),
                    state: State::parse(&state).ok_or_else(|| bad("state"))?,
                    created_at,
                    peer_name,
                    plan_total: from_sql(plan_total),
                    plan_done: from_sql(plan_done),
                })
            },
        )
        .collect()
}

#[cfg(test)]
#[path = "pending_tests.rs"]
mod tests;
