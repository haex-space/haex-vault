//! `link_join_resume_no_sync`: what the new device keeps of a link while it is being filled, so
//! that a break can be continued without the used-up code (spec 106, data-model.md, research R4).
//!
//! One row at most: a vault is filled by one link. Device-local, never synchronized. The session
//! secret is read and written only here; it is never logged and never put in a status.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use zeroize::Zeroizing;

use crate::storage::query::Query;
use crate::sync::servers::ServerConfig;

/// The resume record of the link that fills this vault.
#[derive(Clone, PartialEq, Eq)]
pub struct ResumeRecord {
    /// Names the link on both sides; sent by the main device in `Plan`.
    pub link_id: [u8; 32],
    /// The main device's iroh endpoint id.
    pub host_endpoint: [u8; 32],
    /// The main device's last known address (direct addresses and relay URL), as bytes.
    pub host_addr: Vec<u8>,
    /// The session secret of the first exchange. Key material.
    pub resume_secret: Zeroizing<[u8; 32]>,
    /// The snapshot's total in the size the pages are filled by; only ever grows.
    pub total: u64,
    /// Bytes of pages stored across all attempts; only ever grows.
    pub done: u64,
    /// Milliseconds since the epoch; the retention time counts from here.
    pub started_at: i64,
    /// Consecutive refused dials; reset by a connection that got as far as the proof.
    pub refusals: u32,
}

impl std::fmt::Debug for ResumeRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResumeRecord")
            .field("total", &self.total)
            .field("done", &self.done)
            .field("started_at", &self.started_at)
            .field("refusals", &self.refusals)
            .field("resume_secret", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// Stores `record` as the one record of this vault, replacing an earlier one.
pub fn store(tx: &mut CrdtTransaction<'_>, record: &ResumeRecord) -> haex_crdt::Result<()> {
    tx.execute("DELETE FROM link_join_resume_no_sync", &[])?;
    tx.execute(
        "INSERT INTO link_join_resume_no_sync \
           (link_id, host_endpoint, host_addr, resume_secret, total, done, started_at, refusals) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            record.link_id.as_slice(),
            record.host_endpoint.as_slice(),
            record.host_addr,
            record.resume_secret.as_slice(),
            to_sql(record.total),
            to_sql(record.done),
            record.started_at,
            i64::from(record.refusals),
        ],
    )?;
    Ok(())
}

/// The record, if this vault is being filled by a link.
pub fn load(q: &mut impl Query) -> haex_crdt::Result<Option<ResumeRecord>> {
    type Row = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, i64, i64, i64, i64);
    let rows: Vec<Row> = q.query_map(
        "SELECT link_id, host_endpoint, host_addr, resume_secret, total, done, started_at, refusals \
         FROM link_join_resume_no_sync",
        &[],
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
            ))
        },
    )?;
    let Some((link_id, host_endpoint, host_addr, secret, total, done, started_at, refusals)) =
        rows.into_iter().next()
    else {
        return Ok(None);
    };
    let bad = |what: &str| haex_crdt::Error::consumer(format!("resume record: {what}"));
    let secret = Zeroizing::new(secret);
    Ok(Some(ResumeRecord {
        link_id: link_id.try_into().map_err(|_| bad("link id"))?,
        host_endpoint: host_endpoint.try_into().map_err(|_| bad("endpoint"))?,
        host_addr,
        resume_secret: Zeroizing::new(secret.as_slice().try_into().map_err(|_| bad("secret"))?),
        total: u64::try_from(total).map_err(|_| bad("total"))?,
        done: u64::try_from(done).map_err(|_| bad("done"))?,
        started_at,
        refusals: u32::try_from(refusals).map_err(|_| bad("refusals"))?,
    }))
}

/// Keeps the servers chosen for this join beside the record: a continuation after a restart binds
/// with them again.
pub fn set_servers(tx: &mut CrdtTransaction<'_>, servers: &ServerConfig) -> haex_crdt::Result<()> {
    let text = serde_json::to_string(servers)
        .map_err(|e| haex_crdt::Error::consumer(format!("resume record: servers: {e}")))?;
    tx.execute(
        "UPDATE link_join_resume_no_sync SET servers = ?1",
        params![text],
    )?;
    Ok(())
}

/// The servers chosen for the join, `None` when the record holds none (an older version wrote it).
pub fn servers(q: &mut impl Query) -> haex_crdt::Result<Option<ServerConfig>> {
    let rows: Vec<Option<String>> =
        q.query_map("SELECT servers FROM link_join_resume_no_sync", &[], |r| {
            r.get(0)
        })?;
    let Some(text) = rows.into_iter().next().flatten() else {
        return Ok(None);
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| haex_crdt::Error::consumer(format!("resume record: servers: {e}")))
}

/// Raises the stored bytes to `done`; a smaller value changes nothing. Called after a page is
/// applied, so the count is only ever of pages that are stored.
pub fn set_done(tx: &mut CrdtTransaction<'_>, done: u64) -> haex_crdt::Result<()> {
    tx.execute(
        "UPDATE link_join_resume_no_sync SET done = ?1 WHERE done < ?1",
        params![to_sql(done)],
    )?;
    Ok(())
}

/// Raises the total to `total`; a smaller value changes nothing (the main device's data may have
/// grown while the link was paused, never shrunk the work done).
pub fn set_total(tx: &mut CrdtTransaction<'_>, total: u64) -> haex_crdt::Result<()> {
    tx.execute(
        "UPDATE link_join_resume_no_sync SET total = ?1 WHERE total < ?1",
        params![to_sql(total)],
    )?;
    Ok(())
}

/// Counts one more refused dial and returns the count, `0` when there is no record.
pub fn count_refusal(tx: &mut CrdtTransaction<'_>) -> haex_crdt::Result<u32> {
    tx.execute(
        "UPDATE link_join_resume_no_sync SET refusals = refusals + 1",
        &[],
    )?;
    let count: Option<i64> = tx
        .query_map("SELECT refusals FROM link_join_resume_no_sync", &[], |r| {
            r.get(0)
        })?
        .into_iter()
        .next();
    Ok(count.and_then(|c| u32::try_from(c).ok()).unwrap_or(0))
}

/// A connection got as far as the proof: the refusals before it do not count any more.
pub fn reset_refusals(tx: &mut CrdtTransaction<'_>) -> haex_crdt::Result<()> {
    tx.execute("UPDATE link_join_resume_no_sync SET refusals = 0", &[])?;
    Ok(())
}

/// Deletes the record: the link finished or was cancelled.
pub fn delete(tx: &mut CrdtTransaction<'_>) -> haex_crdt::Result<()> {
    tx.execute("DELETE FROM link_join_resume_no_sync", &[])?;
    Ok(())
}

/// A byte count as SQLite stores it; a count above `i64::MAX` cannot be a size of data.
fn to_sql(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

#[cfg(test)]
#[path = "resume_record_tests.rs"]
mod tests;
