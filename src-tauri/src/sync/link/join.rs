//! The new installation's side of a link (spec 024, FR-023 to FR-025,
//! research R11, contracts/sync-protocol.md `haex-link/1`).
//!
//! [`run`] is the message exchange on one open stream. The vault it fills
//! was created by the caller with the user's own passphrase, which never
//! leaves this device. Everything is applied here as it arrives, and nothing
//! of it counts until the caller keeps the vault: on any error before the
//! `Done` this side sent, the caller deletes it (FR-025).

use std::sync::Arc;
use std::time::Instant;

use tokio::io::{AsyncRead, AsyncWrite};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::storage::query;
use crate::sync::change::PAGE_BUDGET;
use crate::sync::content_keys;
use crate::sync::device_list;
use crate::sync::envelopes;
use crate::sync::inbound::Inbox;
use crate::sync::keys::{self, DeviceKeys};
use crate::sync::link::code::{LinkCode, Role, Transcript};
use crate::sync::link::error::LinkError;
use crate::sync::link::path_log::LinkTimings;
use crate::sync::link::pending::{self, Pending, State};
use crate::sync::link::resume_record::{self, ResumeRecord};
use crate::sync::link::status::LinkProgress;
use crate::sync::link::trust::Trusted;
use crate::sync::link::wire::{read_message, LinkMessage};
use crate::sync::replica::Replica;
use crate::sync::signing;
use crate::sync::wire::{expect_value, write_value, SchemaVersion};
use crate::sync::wire::{FRAME_LIMIT, HANDSHAKE_FRAME_LIMIT};

/// What the new installation needs.
pub struct Join<'a> {
    pub replica: &'a Arc<Replica>,
    pub keys: &'a DeviceKeys,
    /// The device id of the new vault, which the host's list names this
    /// installation by.
    pub vault_device_uuid: Uuid,
    pub code: &'a LinkCode,
    /// The name the user gave this device.
    pub name: &'a str,
    pub schema: SchemaVersion,
    pub now_ms: u64,
    /// The main device's address as this side saw it on the first connection (iroh address as
    /// bytes; empty when unknown), kept in the resume record for dialing it again.
    pub host_addr: &'a [u8],
}

/// Where the link stands, for the progress the user sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    WaitingForConfirmation,
    /// The host's plan is in and the record a break is continued from is stored (spec 106): from
    /// here on the vault can be continued, so it must not be taken back at the next start.
    /// `started_at_ms` is the start of the transfer.
    Planned {
        started_at_ms: i64,
    },
    /// The snapshot arrives, `progress` of the way.
    Transferring {
        progress: LinkProgress,
    },
}

/// A finished link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Joined {
    pub link_id: [u8; 32],
    /// Whether the host made this device a main device.
    pub as_main: bool,
}

/// Runs the joining side on `send`/`recv`, the stream the host opened on the
/// connection from the endpoint `remote_endpoint`. `timings` collects what the pages cost here
/// (spec 106, FR-009); the caller writes it to the log when the link ends.
pub async fn run<W, R>(
    send: &mut W,
    recv: &mut R,
    remote_endpoint: [u8; 32],
    join: &Join<'_>,
    on_stage: impl Fn(Stage),
    on_plan: impl FnOnce(i64) -> Result<(), LinkError>,
    timings: &mut LinkTimings,
) -> Result<Joined, LinkError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncRead + Unpin + Send,
{
    let LinkMessage::Hello {
        nonce_h,
        endpoint_h,
        device_h,
    } = expect_value(recv, HANDSHAKE_FRAME_LIMIT).await?
    else {
        return Err(LinkError::Protocol("expected a Hello"));
    };
    if endpoint_h != remote_endpoint {
        return Err(LinkError::BadProof);
    }
    let nonce_n = *keys::random_bytes::<32>();
    let transcript = Transcript {
        nonce_h,
        nonce_n,
        endpoint_h,
        endpoint_n: join.keys.endpoint_id,
        device_h,
        device_n: join.keys.device_pubkey,
    };
    let proof = LinkMessage::Proof {
        nonce_n,
        endpoint_n: join.keys.endpoint_id,
        device_n: join.keys.device_pubkey,
        vault_device_uuid: join.vault_device_uuid,
        name: join.name.to_string(),
        schema: join.schema,
        mac_n: join.code.proof(Role::Joiner, &transcript),
    };
    write_value(send, &proof, HANDSHAKE_FRAME_LIMIT).await?;

    // A host that does not accept the proof just closes the connection.
    let LinkMessage::HostProof { mac_h } = expect_value(recv, HANDSHAKE_FRAME_LIMIT)
        .await
        .map_err(|_| LinkError::BadProof)?
    else {
        return Err(LinkError::Protocol("expected the host's proof"));
    };
    if !join.code.verify_proof(Role::Host, &transcript, &mac_h) {
        return Err(LinkError::BadProof);
    }

    on_stage(Stage::WaitingForConfirmation);
    match expect_value(recv, FRAME_LIMIT).await? {
        LinkMessage::Decision { accepted: true } => {}
        LinkMessage::Decision { accepted: false } => return Err(LinkError::Declined),
        LinkMessage::Abort { reason } => return Err(LinkError::Aborted(reason)),
        _ => return Err(LinkError::Protocol("expected the host's decision")),
    }
    let trusted = super::trust::receive_trust(send, recv, join.replica).await?;

    let plan_total = match expect_value(recv, FRAME_LIMIT).await? {
        LinkMessage::Plan { total, link_id } => {
            // The record a break is continued from, before the first page (spec 106, T059).
            let (replica, record) = (
                Arc::clone(join.replica),
                ResumeRecord {
                    link_id,
                    host_endpoint: remote_endpoint,
                    host_addr: join.host_addr.to_vec(),
                    resume_secret: join.code.session_secret(&nonce_h, &nonce_n),
                    total,
                    done: 0,
                    started_at: i64::try_from(join.now_ms).unwrap_or(i64::MAX),
                    refusals: 0,
                },
            );
            let started_at_ms = record.started_at;
            tokio::task::spawn_blocking(move || {
                replica.db().write(|tx| resume_record::store(tx, &record))
            })
            .await??;
            on_plan(started_at_ms)?;
            on_stage(Stage::Planned { started_at_ms });
            total
        }
        LinkMessage::Abort { reason } => return Err(LinkError::Aborted(reason)),
        _ => return Err(LinkError::Protocol("expected the plan of the transfer")),
    };
    let snapshot = receive_snapshot(
        send,
        recv,
        join.replica,
        plan_total,
        remote_endpoint,
        &mut |progress| {
            // Only after the page is stored, and only ever up: what a continuation starts from.
            if let Err(error) = join
                .replica
                .db()
                .write(|tx| resume_record::set_done(tx, progress.done))
            {
                log::info!("sync: the progress of a link was not stored: {error}");
            }
            on_stage(Stage::Transferring { progress });
        },
        timings,
    )
    .await?;
    finish(
        send,
        join.replica,
        join.keys,
        join.now_ms,
        snapshot,
        join.code.session_secret(&nonce_h, &nonce_n),
        device_h,
        trusted,
    )
    .await
}

/// Stores what the `Transfer` carried and tells the main device. Shared by the first exchange and
/// the continuation. `resume_secret` is the session secret of the first exchange, `peer_device`
/// the main device's device key and `trusted` what its `Trust` message named.
#[allow(clippy::too_many_arguments)]
pub(super) async fn finish<W: AsyncWrite + Unpin + Send>(
    send: &mut W,
    replica: &Arc<Replica>,
    keys: &DeviceKeys,
    now_ms: u64,
    snapshot: Snapshot,
    resume_secret: Zeroizing<[u8; 32]>,
    peer_device: [u8; 32],
    trusted: Trusted,
) -> Result<Joined, LinkError> {
    let Snapshot {
        link_id,
        envelopes,
        list_payload,
        list_signature,
        vault_secret,
    } = snapshot;
    let record = Received {
        link_id,
        envelopes,
        list_payload,
        list_signature,
        secret: vault_secret.map(|s| Zeroizing::new(s.0)),
        resume_secret,
        peer_device,
        trusted,
    };
    let (replica, own) = (Arc::clone(replica), keys.clone());
    let as_main =
        tokio::task::spawn_blocking(move || store(&replica, &own, record, now_ms)).await??;
    // Everything is stored. A `Done` that does not get through does not undo that: the host keeps
    // its record, and the two devices meet through this device's newer list as soon as both are
    // online (research R20), so the link ends the same way.
    if let Err(error) = write_value(send, &LinkMessage::Done { link_id }, FRAME_LIMIT).await {
        log::info!("sync: the link's Done did not reach the main device: {error}");
    }
    Ok(Joined { link_id, as_main })
}

/// What the `Transfer` message carries, after the last page.
pub(super) struct Snapshot {
    pub(super) link_id: [u8; 32],
    pub(super) envelopes: Vec<content_keys::StoredEnvelope>,
    pub(super) list_payload: Vec<u8>,
    pub(super) list_signature: [u8; 64],
    pub(super) vault_secret: Option<crate::sync::link::wire::SecretBytes>,
}

/// Receives the pages of one connection's plan of `plan_total` bytes until the `Transfer`, storing
/// each as it arrives and reporting what is stored in steps of at most one page, each confirmed by
/// the main device (spec 106 FR-019, SC-007). Shared by the first exchange and the continuation:
/// `on_progress` gets the progress of this connection only, and a continuation adds what the
/// vault held before.
pub(super) async fn receive_snapshot<W, R>(
    send: &mut W,
    recv: &mut R,
    replica: &Arc<Replica>,
    plan_total: u64,
    host_endpoint: [u8; 32],
    on_progress: &mut impl FnMut(LinkProgress),
    timings: &mut LinkTimings,
) -> Result<Snapshot, LinkError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncRead + Unpin + Send,
{
    // The main device's key is on the lists the link trusts, but which entry is the sender is only
    // known by its endpoint until the snapshot is stored (spec 118, FR-017).
    let mut inbox = Inbox::new().from_device(format!(
        "at endpoint {}",
        crate::sync::keys::hex(&host_endpoint)
    ));
    let mut stored = 0u64;
    let mut progress = LinkProgress {
        done: 0,
        total: plan_total,
    };
    on_progress(progress);
    let started = Instant::now();
    loop {
        let waiting = Instant::now();
        match read_message(recv, FRAME_LIMIT).await? {
            LinkMessage::Page(page) => {
                let waited = waiting.elapsed();
                timings.first_page(started.elapsed());
                let size = page.size();
                let replica = Arc::clone(replica);
                let applying = Instant::now();
                let (back, received) = tokio::task::spawn_blocking(move || {
                    let received = inbox.receive(&replica, page);
                    (inbox, received)
                })
                .await?;
                inbox = back;
                timings.page(size, waited, applying.elapsed());
                stored = stored.saturating_add(received?.stored_bytes);
                let target = stored;
                if target > progress.total || target < progress.done {
                    return Err(LinkError::Protocol("stored progress is outside the plan"));
                }
                // A page may hold the groups of several earlier ones. Report those bytes
                // in one-page steps, each confirmed by the main device, so neither side can jump
                // more than a page ahead of the other (spec 106 SC-007).
                loop {
                    let done = target.min(progress.done.saturating_add(PAGE_BUDGET as u64));
                    let page_done = done == target;
                    progress.done = done;
                    on_progress(progress);
                    write_value(send, &LinkMessage::Applied { done, page_done }, FRAME_LIMIT)
                        .await?;
                    match read_message(recv, FRAME_LIMIT).await? {
                        LinkMessage::AppliedAck { done: acknowledged } if acknowledged == done => {
                            if page_done {
                                break;
                            }
                        }
                        LinkMessage::Abort { reason } => return Err(LinkError::Aborted(reason)),
                        _ => {
                            return Err(LinkError::Protocol(
                                "expected acknowledgement receipt from the main device",
                            ));
                        }
                    }
                }
            }
            LinkMessage::Transfer {
                link_id,
                envelopes,
                list_payload,
                list_signature,
                vault_secret,
            } => {
                return Ok(Snapshot {
                    link_id,
                    envelopes,
                    list_payload,
                    list_signature: list_signature.0,
                    vault_secret,
                })
            }
            LinkMessage::Abort { reason } => return Err(LinkError::Aborted(reason)),
            _ => return Err(LinkError::Protocol("expected a page or the transfer")),
        }
    }
}

/// What the transfer carried besides the snapshot.
struct Received {
    link_id: [u8; 32],
    envelopes: Vec<content_keys::StoredEnvelope>,
    list_payload: Vec<u8>,
    list_signature: [u8; 64],
    secret: Option<Zeroizing<[u8; 32]>>,
    resume_secret: Zeroizing<[u8; 32]>,
    peer_device: [u8; 32],
    trusted: Trusted,
}

/// Checks and stores the new list, the envelopes and the vault secret in one
/// transaction, then records the link as awaiting publication. Returns
/// whether this device is a main device now.
fn store(
    replica: &Replica,
    own: &DeviceKeys,
    received: Received,
    now_ms: u64,
) -> Result<bool, LinkError> {
    crate::sync::column_signer::write_and_reload(replica.db(), |tx| {
        let list_error =
            |reason: &str| haex_crdt::Error::consumer(LinkError::List(reason.to_string()));
        let vault = keys::vault_pubkey(tx)?
            .ok_or_else(|| list_error("the snapshot named no vault identity"))?;
        if vault != received.trusted.vault {
            return Err(list_error(
                "the snapshot names another vault key than the link did",
            ));
        }
        let signed =
            device_list::check_pushed(&received.list_payload, &received.list_signature, &vault)
                .map_err(|e| list_error(&e.to_string()))?;
        let entry = signed
            .list
            .device(&own.device_pubkey)
            .ok_or_else(|| list_error("the new list does not name this device"))?;
        if entry.endpoint_id != own.endpoint_id
            || entry.vault_device_uuid != replica.db().device_id()
        {
            return Err(list_error("the new list names this device differently"));
        }
        let as_main = entry.role == device_list::Role::Main;
        if as_main != received.secret.is_some() {
            return Err(list_error("the vault secret does not fit the role"));
        }
        if let Some(secret) = &received.secret {
            if signing::xonly_public_key(secret).ok() != Some(vault) {
                return Err(list_error("the vault secret is not this vault's"));
            }
            keys::store_vault_secret(tx, secret)?;
        }
        received.trusted.store_lists(tx, &vault)?;
        device_list::insert(tx, &signed)?;
        crate::contacts::card::own_card::refresh_quietly(tx);
        envelopes::insert_envelopes(tx, &received.envelopes)?;
        let rows = device_list::load_all(tx)?;
        let valid = device_list::valid_lists(&rows, &vault);
        if !valid.contains_key(&signed.hash) {
            return Err(list_error(&format!(
                "the new list is not valid on top of the snapshot ({})",
                device_list::explain(&rows, &vault, &signed.hash)
            )));
        }
        if content_keys::unwrap_own_envelopes(tx, own, &valid)? == 0 {
            return Err(list_error("no content key could be opened"));
        }
        // The link is stored whole: nothing is left to continue.
        resume_record::delete(tx)?;
        pending::store(
            tx,
            &Pending {
                link_id: received.link_id,
                peer_device: received.peer_device,
                list_hash: signed.hash,
                list_payload: received.list_payload.clone(),
                list_signature: received.list_signature,
                as_main,
                resume_secret: received.resume_secret.clone(),
                state: State::AwaitingPublication,
                created_at: i64::try_from(now_ms).unwrap_or(i64::MAX),
                peer_name: None,
                plan_total: None,
                plan_done: None,
            },
        )?;
        Ok(as_main)
    })
    .map_err(|e| match e {
        haex_crdt::Error::Consumer(inner) => match inner.downcast::<LinkError>() {
            Ok(link) => *link,
            Err(inner) => LinkError::Crdt(haex_crdt::Error::Consumer(inner)),
        },
        other => LinkError::Crdt(other),
    })
}

/// Drops only stale link records on the joining side.
///
/// A locally received transfer already inserts the new device list before the
/// joiner sends `Done`, so the effective list is not publication evidence.
/// Cleanup after a host publication is handled by
/// [`finish_pending_after_host_publication`] from the remote-pull path.
pub fn finish_pending(replica: &Replica, now_ms: i64) -> haex_crdt::Result<usize> {
    replica.db().write(|tx| pending::delete_stale(tx, now_ms))
}

/// Drops join records after a device-list update arrived through sync.
///
/// The caller supplies this evidence by choosing this function only from the
/// remote-pull callback. That keeps a list inserted by the link transfer
/// itself from being mistaken for the host's later publication.
pub fn finish_pending_after_host_publication(
    replica: &Replica,
    own: &DeviceKeys,
    vault: [u8; 32],
    now_ms: i64,
) -> haex_crdt::Result<usize> {
    replica.db().write(|tx| {
        let valid = device_list::valid_lists(&device_list::load_all(tx)?, &vault);
        let listed = device_list::effective(&valid)
            .is_some_and(|signed| signed.list.device(&own.device_pubkey).is_some());
        let mut dropped = pending::delete_stale(tx, now_ms)?;
        if listed {
            for record in pending::load_all(tx)? {
                if record.state == State::AwaitingPublication {
                    pending::delete(tx, &record.link_id)?;
                    dropped += 1;
                }
            }
        }
        Ok(dropped)
    })
}

/// Whether this vault has finished a link and waits for the host's list.
pub fn awaiting_publication(replica: &Replica) -> haex_crdt::Result<bool> {
    query::read(replica.db(), |r| {
        Ok(pending::load_all(r)?
            .iter()
            .any(|p| p.state == State::AwaitingPublication))
    })
}
