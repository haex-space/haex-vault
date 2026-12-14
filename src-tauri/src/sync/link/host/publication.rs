//! Making the new device list part of the vault and finishing links left awaiting publication.

use crate::sync::device_list::{self};
use crate::sync::envelopes;
use crate::sync::keys::DeviceKeys;
use crate::sync::link::error::LinkError;
use crate::sync::link::pending::{self, State};
use crate::sync::replica::Replica;
use std::sync::Arc;

/// A [`LinkError`] that crossed a storage transaction as a consumer error,
/// or the storage error itself.
pub(super) fn unwrap_link_error(error: haex_crdt::Error) -> LinkError {
    match error {
        haex_crdt::Error::Consumer(inner) => match inner.downcast::<LinkError>() {
            Ok(link) => *link,
            Err(inner) => LinkError::Crdt(haex_crdt::Error::Consumer(inner)),
        },
        other => LinkError::Crdt(other),
    }
}

/// Makes the new list part of the vault, in two committed steps so that a
/// crash between them is finished by [`finish_pending`]: the record moves to
/// `awaiting_publication`, then list and envelopes are stored and the record
/// goes. Idempotent (contracts/sync-protocol.md).
pub async fn publish(
    replica: &Arc<Replica>,
    keys: &DeviceKeys,
    vault: [u8; 32],
    link_id: &[u8; 32],
) -> Result<bool, LinkError> {
    let (replica, keys, link_id) = (Arc::clone(replica), keys.clone(), *link_id);
    Ok(tokio::task::spawn_blocking(move || {
        replica
            .db()
            .write(|tx| pending::set_state(tx, &link_id, State::AwaitingPublication))?;
        publish_now(&replica, &keys, vault, &link_id)
    })
    .await??)
}

/// Stores the list and envelopes of a record in `awaiting_publication`;
/// `false` when there is no such record (already published).
pub(super) fn publish_now(
    replica: &Replica,
    keys: &DeviceKeys,
    vault: [u8; 32],
    link_id: &[u8; 32],
) -> haex_crdt::Result<bool> {
    crate::sync::column_signer::write_and_reload(replica.db(), |tx| {
        let Some(mut record) = pending::load_all(tx)?
            .into_iter()
            .find(|p| &p.link_id == link_id && p.state == State::AwaitingPublication)
        else {
            return Ok(false);
        };
        let prepared =
            device_list::check_pushed(&record.list_payload, &record.list_signature, &vault)
                .map_err(haex_crdt::Error::consumer)?;
        let rows = device_list::load_all(tx)?;
        let valid = device_list::valid_lists(&rows, &vault);
        let effective = device_list::effective(&valid).cloned().ok_or_else(|| {
            haex_crdt::Error::consumer(LinkError::List("no effective list".into()))
        })?;
        let signed = if prepared.list.base_list_hash == Some(effective.hash) {
            prepared
        } else {
            // A paused link may outlive another completed device link. Rebase this addition on the
            // current effective list so publishing it cannot drop devices that joined meanwhile.
            let next = device_list::merge_next(
                &effective,
                &[&prepared],
                keys.device_pubkey,
                super::super::host_task::now_ms(),
            );
            if !next
                .devices
                .iter()
                .any(|device| device.device_pubkey == record.peer_device)
            {
                pending::delete(tx, link_id)?;
                return Ok(false);
            }
            let secret = crate::sync::keys::vault_secret(tx)?
                .ok_or_else(|| haex_crdt::Error::consumer(LinkError::NotMainDevice))?;
            let rebased =
                device_list::sign_list(next, &secret).map_err(haex_crdt::Error::consumer)?;
            record.list_hash = rebased.hash;
            record.list_payload = rebased.payload.clone();
            record.list_signature = rebased.signature;
            pending::store(tx, &record)?;
            rebased
        };
        device_list::insert(tx, &signed)?;
        crate::contacts::card::own_card::refresh_quietly(tx);
        let held = envelopes::held_keys(tx)?;
        let wrapped = envelopes::envelopes_for(&held, &signed, keys, &record.peer_device)?;
        envelopes::insert_envelopes(tx, &wrapped)?;
        pending::delete(tx, link_id)?;
        Ok(true)
    })
}

/// Drops the records of links whose new device is on the effective list
/// already: the device's `Done` never reached this one, and the list came
/// through the device itself when they met, so there is nothing to publish.
/// Only records still `transferring` are dropped; one in `awaiting_publication`
/// is published by [`finish_pending`], which also wraps the keys for the device.
/// Returns how many records it dropped.
pub fn drop_listed(replica: &Replica, vault: [u8; 32]) -> haex_crdt::Result<usize> {
    replica.db().write(|tx| {
        let valid = device_list::valid_lists(&device_list::load_all(tx)?, &vault);
        let Some(effective) = device_list::effective(&valid) else {
            return Ok(0);
        };
        let mut dropped = 0;
        for record in pending::load_all(tx)? {
            if record.state == State::Transferring
                && effective.list.device(&record.peer_device).is_some()
            {
                pending::delete(tx, &record.link_id)?;
                dropped += 1;
            }
        }
        Ok(dropped)
    })
}

/// Finishes every link that reached `awaiting_publication` before this
/// device stopped, and drops records too old to matter. Run when a vault
/// opens; returns how many lists it published.
pub fn finish_pending(
    replica: &Replica,
    keys: &DeviceKeys,
    vault: [u8; 32],
    now_ms: i64,
) -> haex_crdt::Result<usize> {
    replica.db().write(|tx| pending::delete_stale(tx, now_ms))?;
    drop_listed(replica, vault)?;
    let open: Vec<[u8; 32]> = crate::storage::query::read(replica.db(), |r| {
        Ok(pending::load_all(r)?
            .into_iter()
            .filter(|p| p.state == State::AwaitingPublication)
            .map(|p| p.link_id)
            .collect())
    })?;
    let mut published = 0;
    for link_id in open {
        if publish_now(replica, keys, vault, &link_id)? {
            published += 1;
        }
    }
    Ok(published)
}
