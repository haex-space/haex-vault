//! The one-time notice of the update to one profile each (spec 083 FR-036): how many external agents
//! and models have other rights after it. Device-local (`haex_agent_profile_notice_no_sync`, one row
//! per device): only the device whose execution of the update deleted the rows records it, and the
//! user dismisses it there.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use crate::storage::query::Query;

/// Records that `changed` agents and models have other rights now, replacing an earlier notice of
/// this device that was not dismissed yet.
pub fn record(tx: &mut CrdtTransaction<'_>, device: Uuid, changed: usize) -> haex_crdt::Result<()> {
    tx.execute(
        "INSERT INTO haex_agent_profile_notice_no_sync (vault_device_uuid, changed) \
         VALUES (?1, ?2) \
         ON CONFLICT(vault_device_uuid) DO UPDATE SET changed = excluded.changed",
        params![
            device.to_string(),
            i64::try_from(changed).unwrap_or(i64::MAX)
        ],
    )?;
    Ok(())
}

/// How many agents and models changed, while the notice of `device` stands.
pub fn pending(q: &mut impl Query, device: Uuid) -> haex_crdt::Result<Option<usize>> {
    Ok(q.query_row(
        "SELECT changed FROM haex_agent_profile_notice_no_sync WHERE vault_device_uuid = ?1",
        params![device.to_string()],
        |row| row.get::<_, i64>(0),
    )?
    .map(|changed| usize::try_from(changed).unwrap_or(0)))
}

/// Dismisses the notice of `device`; nothing happens when there is none.
pub fn dismiss(tx: &mut CrdtTransaction<'_>, device: Uuid) -> haex_crdt::Result<()> {
    tx.execute(
        "DELETE FROM haex_agent_profile_notice_no_sync WHERE vault_device_uuid = ?1",
        params![device.to_string()],
    )?;
    Ok(())
}
