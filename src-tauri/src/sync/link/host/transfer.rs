//! What the host sends the new device: the snapshot pages, the prepared list and envelopes and the transfer message.

use super::{unwrap_link_error, Host};
use crate::sync::device_list::{self, DeviceList, ListedDevice, Role as ListRole};
use crate::sync::envelopes;
use crate::sync::keys::{self, DeviceKeys};
use crate::sync::link::applied;
use crate::sync::link::error::LinkError;
use crate::sync::link::page_delay;
use crate::sync::link::path_log::LinkTimings;
use crate::sync::link::pending::{self, Pending, State};
use crate::sync::link::status::LinkProgress;
use crate::sync::link::wire::{LinkMessage, SecretBytes};
use crate::sync::outbound::Outbox;
use crate::sync::replica::Replica;
use crate::sync::wire::FRAME_LIMIT;
use crate::sync::wire::{write_value, Signature};
use std::sync::Arc;
use std::time::Instant;
use tokio::io::{AsyncRead, AsyncWrite};
use zeroize::Zeroizing;

/// Writes each page, waits until the new device has stored it, then sends the transfer record.
/// `first_exchange` is false for a continuation after a break: the e2e hold of the pages
/// ([`page_delay`]) applies to the first exchange only, so a continued link is not held back again.
pub(in super::super) async fn send_snapshot<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    send: &mut W,
    recv: &mut R,
    outbox: &mut Outbox,
    transfer: &LinkMessage,
    plan: LinkProgress,
    on_progress: &mut impl FnMut([u8; 32], LinkProgress),
    options: SendSnapshotOptions<'_>,
) -> Result<LinkMessage, LinkError> {
    let link_id = match transfer {
        LinkMessage::Transfer { link_id, .. } => *link_id,
        _ => return Err(LinkError::Protocol("expected a transfer")),
    };
    let started = Instant::now();
    let mut done = plan.done;
    loop {
        let built = Instant::now();
        let Some(page) = outbox.next_page() else {
            break;
        };
        if options.first_exchange {
            page_delay::wait().await;
        }
        let size = page.size();
        write_value(send, &LinkMessage::Page(page), FRAME_LIMIT).await?;
        let written = Instant::now();
        options.timings.first_page(written.duration_since(started));
        let acknowledgement =
            applied::read_page(recv, send, plan, link_id, done, &mut *on_progress).await;
        // The main device's work on a page is building and writing it; the rest is waiting for the
        // new device to store it.
        options
            .timings
            .page(size, written.elapsed(), written.duration_since(built));
        done = acknowledgement?;
    }
    write_value(send, transfer, FRAME_LIMIT).await?;
    applied::read_until_other(
        recv,
        LinkProgress {
            done,
            total: plan.total,
        },
        link_id,
        on_progress,
    )
    .await
}

/// Timing data and the test-only delay mode for one snapshot exchange.
pub(in super::super) struct SendSnapshotOptions<'a> {
    pub timings: &'a mut LinkTimings,
    pub first_exchange: bool,
}

/// The new device as it introduced itself.
pub(super) struct Joiner {
    pub(super) device: [u8; 32],
    pub(super) endpoint: [u8; 32],
    pub(super) vault_device_uuid: uuid::Uuid,
    pub(super) name: String,
}

/// What goes to the new device besides the snapshot.
pub(super) struct Prepared {
    pub(super) link_id: [u8; 32],
    pub(super) envelopes: Vec<crate::sync::content_keys::StoredEnvelope>,
    pub(super) list_payload: Vec<u8>,
    pub(super) list_signature: [u8; 64],
    pub(super) vault_secret: Option<SecretBytes>,
}

/// Signs the new device list, wraps every content key for the new device
/// and stores the pending record, all before anything is sent (FR-025).
pub(super) async fn prepare(
    host: &Host<'_>,
    joiner: Joiner,
    as_main: bool,
    resume_secret: Zeroizing<[u8; 32]>,
) -> Result<Prepared, LinkError> {
    let replica = Arc::clone(host.replica);
    let (own, vault, now) = (host.keys.clone(), host.vault, host.now_ms);
    tokio::task::spawn_blocking(move || {
        replica.db().write(|tx| {
            let vault_secret = keys::vault_secret(tx)?
                .ok_or_else(|| haex_crdt::Error::consumer(LinkError::NotMainDevice))?;
            let valid = device_list::valid_lists(&device_list::load_all(tx)?, &vault);
            let effective = device_list::effective(&valid)
                .ok_or_else(|| haex_crdt::Error::consumer(LinkError::List("none".into())))?
                .clone();
            let held = envelopes::held_keys(tx)?;
            let newest = held.first().ok_or_else(|| {
                haex_crdt::Error::consumer(LinkError::List("no content key".into()))
            })?;
            let entry = ListedDevice {
                device_pubkey: joiner.device,
                endpoint_id: joiner.endpoint,
                role: if as_main {
                    ListRole::Main
                } else {
                    ListRole::Linked
                },
                vault_device_uuid: joiner.vault_device_uuid,
                name_sealed: crate::sync::content_keys::seal_name(
                    newest,
                    &joiner.device,
                    &joiner.name,
                ),
                added_at: now,
            };
            let mut devices = effective.list.devices.clone();
            devices.push(entry);
            let next = DeviceList {
                generation: effective.list.generation + 1,
                base_list_hash: Some(effective.hash),
                issued_by: own.device_pubkey,
                issued_at: now,
                devices,
                ..effective.list.clone()
            };
            next.check_structure()
                .map_err(|e| haex_crdt::Error::consumer(LinkError::List(e.to_string())))?;
            let signed =
                device_list::sign_list(next, &vault_secret).map_err(haex_crdt::Error::consumer)?;
            let wrapped = envelopes::envelopes_for(&held, &signed, &own, &joiner.device)?;
            let link_id = *keys::random_bytes::<32>();
            pending::store(
                tx,
                &Pending {
                    link_id,
                    peer_device: joiner.device,
                    list_hash: signed.hash,
                    list_payload: signed.payload.clone(),
                    list_signature: signed.signature,
                    as_main,
                    resume_secret: resume_secret.clone(),
                    state: State::Transferring,
                    created_at: i64::try_from(now).unwrap_or(i64::MAX),
                    peer_name: Some(joiner.name.clone()),
                    plan_total: None,
                    plan_done: None,
                },
            )?;
            Ok(Prepared {
                link_id,
                envelopes: wrapped,
                list_payload: signed.payload,
                list_signature: signed.signature,
                vault_secret: as_main.then(|| SecretBytes(*vault_secret)),
            })
        })
    })
    .await?
    .map_err(unwrap_link_error)
}

/// Notes in the record of `link_id` how many bytes were sent in all attempts; it only ever grows.
/// A report, not a condition: when it cannot be stored the link goes on.
pub(in super::super) fn store_plan_done(replica: &Replica, link_id: &[u8; 32], done: u64) {
    if let Err(error) = replica
        .db()
        .write(|tx| pending::set_plan_done(tx, link_id, done))
    {
        log::info!("sync: the progress of a link was not stored: {error}");
    }
}

/// The `Transfer` message of the link `record` names: the content keys wrapped for the new
/// device under the new list, the list, and the vault secret when the new device becomes a main
/// device. Everything comes from the stored record and this vault, so a continuation after a
/// break (spec 106) sends the same as the first exchange would have (`publish_now` derives the
/// envelopes the same way).
pub(in super::super) async fn transfer_message(
    replica: &Arc<Replica>,
    keys: &DeviceKeys,
    vault: [u8; 32],
    record: &Pending,
) -> Result<LinkMessage, LinkError> {
    let (replica, own, record) = (Arc::clone(replica), keys.clone(), record.clone());
    tokio::task::spawn_blocking(move || {
        crate::storage::query::read(replica.db(), |r| {
            let signed =
                device_list::check_pushed(&record.list_payload, &record.list_signature, &vault)
                    .map_err(haex_crdt::Error::consumer)?;
            let held = envelopes::held_keys(r)?;
            let wrapped = envelopes::envelopes_for(&held, &signed, &own, &record.peer_device)?;
            let vault_secret = if record.as_main {
                Some(SecretBytes(*keys::vault_secret(r)?.ok_or_else(|| {
                    haex_crdt::Error::consumer(LinkError::NotMainDevice)
                })?))
            } else {
                None
            };
            Ok(LinkMessage::Transfer {
                link_id: record.link_id,
                envelopes: wrapped,
                list_payload: record.list_payload.clone(),
                list_signature: Signature(record.list_signature),
                vault_secret,
            })
        })
    })
    .await?
    .map_err(unwrap_link_error)
}
