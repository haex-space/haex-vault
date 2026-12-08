//! Parking outbox rows for a vault that takes no messages from this vault, and resuming them when it answers that it may write again.

use super::super::{from_json, to_json, FailReason, PARKED};
use crate::chat::peer::session::Me;
use crate::chat::peer::{ids, targets};
use crate::error::Result;
use crate::sync::keys::hex;
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;

/// A row that awaits a vault: its id, message id and pending vaults.
pub(super) type AwaitingRow = (String, Option<String>, Vec<String>);

/// The rows that await `vault`.
pub(super) fn awaiting_rows(tx: &mut CrdtTransaction<'_>, vault: &str) -> Result<Vec<AwaitingRow>> {
    let rows = tx.query_map(
        "SELECT id, message_id, pending, awaiting FROM chat_outbox_no_sync",
        &[],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        },
    )?;
    let mut found = Vec::new();
    for (id, message_id, pending, awaiting) in rows {
        let awaiting: Vec<String> = from_json(&awaiting)?;
        if awaiting.iter().any(|awaited| awaited == vault) {
            found.push((id, message_id, from_json(&pending)?));
        }
    }
    Ok(found)
}

/// `vault` answered that it takes no messages from this vault (spec 099 FR-010): every row awaiting
/// it stops sending to it, its undelivered deliveries fail with `blocked`, and a row with nothing
/// else pending parks. The vault stays awaited, so [`resume_vault`] finds the rows again.
pub fn park_vault(tx: &mut CrdtTransaction<'_>, vault: &str, now: i64) -> Result<()> {
    for (id, message_id, mut pending) in awaiting_rows(tx, vault)? {
        park_row(tx, &id, message_id.as_deref(), &mut pending, vault, now)?;
    }
    Ok(())
}

/// Parks one outbox row for a blocked vault. Used when a new message is queued after a block, so
/// sending each message does not rescan every older row in the outbox.
pub fn park_one(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    message_id: &str,
    vault: &str,
    now: i64,
) -> Result<()> {
    let pending: Option<String> = tx.query_row(
        "SELECT pending FROM chat_outbox_no_sync WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )?;
    let Some(pending) = pending else {
        return Ok(());
    };
    let mut pending: Vec<String> = from_json(&pending)?;
    park_row(tx, id, Some(message_id), &mut pending, vault, now)
}

pub(super) fn park_row(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    message_id: Option<&str>,
    pending: &mut Vec<String>,
    vault: &str,
    now: i64,
) -> Result<()> {
    pending.retain(|waiting| waiting != vault);
    let next_at: Option<i64> = pending.is_empty().then_some(PARKED);
    tx.execute(
        "UPDATE chat_outbox_no_sync SET pending = ?2, next_at = COALESCE(?3, next_at) \
         WHERE id = ?1",
        params![id, to_json(pending)?, next_at],
    )?;
    if let Some(message) = message_id.and_then(|id| id.parse().ok()) {
        tx.execute(
            "UPDATE chat_deliveries SET failed_at = COALESCE(failed_at, ?2), failed_reason = ?3 \
             WHERE id = ?1 AND delivered_at IS NULL",
            params![
                ids::delivery_id(message, vault).to_string(),
                now,
                FailReason::Blocked.code()
            ],
        )?;
    }
    Ok(())
}

/// `vault` answered that this vault may write (spec 099 FR-008): every row awaiting it is due at
/// once, and the `blocked` failures of its deliveries are gone. Its cached wraps are cleared so a
/// knock that already consumed the ratchet key gets a fresh wrap; other recipients keep theirs.
pub fn resume_vault(tx: &mut CrdtTransaction<'_>, me: &Me, vault: &str, now: i64) -> Result<()> {
    for (id, message_id, mut pending) in awaiting_rows(tx, vault)? {
        if !pending.iter().any(|waiting| waiting == vault) {
            pending.push(vault.to_owned());
        }
        invalidate_vault_wraps(tx, me, &id, vault)?;
        tx.execute(
            "UPDATE chat_outbox_no_sync SET pending = ?2, attempts = 0, next_at = ?3, \
               created_at = ?3, last_error = NULL WHERE id = ?1",
            params![id, to_json(&pending)?, now],
        )?;
        if let Some(message) = message_id.and_then(|id| id.parse().ok()) {
            tx.execute(
                "UPDATE chat_deliveries SET failed_at = NULL, failed_reason = NULL \
                 WHERE id = ?1 AND failed_reason = ?2",
                params![
                    ids::delivery_id(message, vault).to_string(),
                    FailReason::Blocked.code()
                ],
            )?;
        }
    }
    Ok(())
}

/// Drops only the cached wraps for `vault`, so a resumed message gets fresh ratchet keys without
/// making the still valid wraps for other recipients unreadable.
pub(super) fn invalidate_vault_wraps(
    tx: &mut CrdtTransaction<'_>,
    me: &Me,
    outbox_id: &str,
    vault: &str,
) -> Result<()> {
    for device in targets::of(tx, me, vault)?.devices {
        tx.execute(
            "DELETE FROM chat_outbox_sealed_no_sync \
             WHERE outbox_id = ?1 AND recipient_device = ?2",
            params![outbox_id, hex(&device)],
        )?;
    }
    Ok(())
}
