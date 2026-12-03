//! The links a main device has paused: the new device broke off and may come back (spec 106,
//! FR-014 to FR-016, research R11).
//!
//! They are read from the database, not kept in memory: a record that is still `transferring`
//! and younger than the retention time is a paused link when no connection works on it, so a
//! restart of the main device does not lose them, and cancelling one only deletes its record (a
//! new device that returns is then refused like any stranger).

use serde::Serialize;
use ts_rs::TS;

use crate::storage::query;
use crate::sync::device_list;
use crate::sync::keys;
use crate::sync::link::pending::{self, Pending, MAX_AGE_MS};
use crate::sync::link::resume_host::ResumeHost;
use crate::sync::link::status::LinkProgress;
use crate::sync::replica::Replica;

/// One paused link, as the interface lists it. Names the link by its id as hex, never by its
/// secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct PausedLink {
    /// The link id as hex.
    pub link_id: String,
    /// The name the new device gave itself; `None` for a record from before the name was kept.
    #[ts(optional)]
    pub new_device_name: Option<String>,
    /// How far the transfer had come, when the main device knows.
    #[ts(optional)]
    pub progress: Option<LinkProgress>,
    /// Milliseconds since the epoch when the link can no longer be continued.
    #[ts(type = "number")]
    pub expires_at: u64,
}

/// The paused links of the vault at `now_ms`: the records still `transferring` and young enough,
/// without the one a live link works on (`live_remote`, the endpoint id as hex of the new device
/// of the link on screen) and the ones a continuation runs for now.
pub fn list(
    replica: &Replica,
    vault: [u8; 32],
    now_ms: u64,
    live_remote: Option<&str>,
    resume: &ResumeHost,
) -> haex_crdt::Result<Vec<PausedLink>> {
    let now = i64::try_from(now_ms).unwrap_or(i64::MAX);
    let records = query::read(replica.db(), |r| pending::load_paused(r, now))?;
    Ok(records
        .into_iter()
        .filter(|record| !resume.is_running(&record.link_id))
        .filter(|record| {
            live_remote.is_none_or(|live| endpoint_of(record, vault) != Some(live.into()))
        })
        .map(paused)
        .collect())
}

/// The endpoint id as hex of the new device the record names.
fn endpoint_of(record: &Pending, vault: [u8; 32]) -> Option<String> {
    device_list::check_pushed(&record.list_payload, &record.list_signature, &vault)
        .ok()
        .and_then(|signed| {
            signed
                .list
                .device(&record.peer_device)
                .map(|device| keys::hex(&device.endpoint_id))
        })
}

fn paused(record: Pending) -> PausedLink {
    let created = u64::try_from(record.created_at).unwrap_or(0);
    PausedLink {
        link_id: keys::hex(&record.link_id),
        new_device_name: record.peer_name,
        progress: record.plan_total.map(|total| LinkProgress {
            done: record.plan_done.unwrap_or(0).min(total),
            total,
        }),
        expires_at: created.saturating_add(MAX_AGE_MS as u64),
    }
}

/// Cancels a paused link: its record goes, so a returning new device is refused. `false` when
/// there was no such record.
pub fn cancel(replica: &Replica, link_id: &[u8; 32]) -> haex_crdt::Result<bool> {
    replica.db().write(|tx| {
        let known = pending::load_all(tx)?
            .iter()
            .any(|record| &record.link_id == link_id);
        pending::delete(tx, link_id)?;
        Ok(known)
    })
}
