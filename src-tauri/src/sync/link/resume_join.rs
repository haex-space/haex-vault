//! The new device's side of continuing a link after a break (spec 106, research R4 to R6,
//! contracts/wire.md `haex-link-resume/2`).
//!
//! [`run`] is the exchange on one open stream to the main device, which the caller dialed on
//! `haex-link-resume/2`. The vault is the partly filled one of the first exchange: its pages stay
//! stored, and the main device sends what its vector lacks. The receive loop and the end (store
//! the list, say `Done`) are the first exchange's functions, so a continued link ends exactly as
//! an uninterrupted one. A page sent twice changes no row: applying is idempotent (research R6).

use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};

use crate::sync::device_list::DeviceList;
use crate::sync::handshake::local_schema;
use crate::sync::keys::{self, DeviceKeys};
use crate::sync::link::code::{
    resume_mac_new, vector_hash, verify_resume_mac_host, ResumeAccept, ResumeHello,
};
use crate::sync::link::error::LinkError;
use crate::sync::link::join::{finish, receive_snapshot, Joined, Stage};
use crate::sync::link::path_log::LinkTimings;
use crate::sync::link::resume_record::{self, ResumeRecord};
use crate::sync::link::status::LinkProgress;
use crate::sync::link::wire::{read_message, LinkMessage};
use crate::sync::replica::Replica;
use crate::sync::wire::{write_value, WireError, HANDSHAKE_FRAME_LIMIT};

/// What the new device continues from.
pub struct ResumeJoin<'a> {
    pub replica: &'a Arc<Replica>,
    pub keys: &'a DeviceKeys,
    /// The record of the first exchange.
    pub record: &'a ResumeRecord,
    pub now_ms: u64,
    /// Set once the main device's proof checked: a connection that got that far was the main
    /// device, which a stranger cannot be, so the refusals before it stop counting.
    pub reached_proof: &'a std::sync::atomic::AtomicBool,
}

/// Continues the link on `send`/`recv`, the stream to the endpoint `remote_endpoint`. `on_stage`
/// learns how far the link has come, counted over every attempt; `timings` collects what the pages
/// cost (FR-009).
pub async fn run<W, R>(
    send: &mut W,
    recv: &mut R,
    remote_endpoint: [u8; 32],
    join: &ResumeJoin<'_>,
    on_stage: impl Fn(Stage),
    timings: &mut LinkTimings,
) -> Result<Joined, LinkError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncRead + Unpin + Send,
{
    let record = join.record;
    if remote_endpoint != record.host_endpoint {
        return Err(LinkError::BadProof);
    }
    let replica = Arc::clone(join.replica);
    let vector = tokio::task::spawn_blocking(move || replica.db().progress()).await??;
    let nonce_n = *keys::random_bytes::<32>();
    let hello = ResumeHello {
        link_id: record.link_id,
        nonce_n,
        endpoint_n: join.keys.endpoint_id,
        endpoint_h: record.host_endpoint,
        vector_hash: vector_hash(&vector),
        schema: local_schema(),
    };
    let mac_n = resume_mac_new(&record.resume_secret, &hello);
    write_value(
        send,
        &LinkMessage::ResumeHello {
            link_id: record.link_id,
            nonce_n,
            vector,
            schema: hello.schema,
            mac_n,
        },
        HANDSHAKE_FRAME_LIMIT,
    )
    .await?;

    // A main device that does not accept the hello closes without a message (research R8).
    let LinkMessage::ResumeAccept {
        nonce_h,
        total_remaining,
        schema,
        mac_h,
    } = read_message(recv, HANDSHAKE_FRAME_LIMIT)
        .await
        .map_err(|error| match error {
            LinkError::Wire(WireError::Closed) => LinkError::Refused,
            other => other,
        })?
    else {
        return Err(LinkError::Protocol(
            "expected the acceptance of the continuation",
        ));
    };
    let accept = ResumeAccept {
        link_id: record.link_id,
        nonce_n,
        nonce_h,
        endpoint_n: join.keys.endpoint_id,
        endpoint_h: record.host_endpoint,
        total_remaining,
        schema,
    };
    if !verify_resume_mac_host(&record.resume_secret, &accept, &mac_h) {
        return Err(LinkError::BadProof);
    }
    join.reached_proof
        .store(true, std::sync::atomic::Ordering::SeqCst);
    if schema != local_schema() {
        return Err(LinkError::Incompatible);
    }
    let trusted = super::trust::receive_trust(send, recv, join.replica).await?;

    // What the vault held before this connection counts as done, and the total only grows: a
    // host whose data grew while the link was paused raises it without taking progress back.
    let total = record.total.max(record.done + total_remaining);
    let before = total - total_remaining;
    let replica = Arc::clone(join.replica);
    tokio::task::spawn_blocking(move || {
        replica.db().write(|tx| resume_record::set_total(tx, total))
    })
    .await??;
    let replica = Arc::clone(join.replica);
    let snapshot = receive_snapshot(
        send,
        recv,
        join.replica,
        total_remaining,
        record.host_endpoint,
        &mut |connection: LinkProgress| {
            let shown = LinkProgress {
                done: before + connection.done,
                total,
            };
            // Only after the page is stored, so the count is of pages that are there; it only
            // ever grows.
            if let Err(error) = replica
                .db()
                .write(|tx| resume_record::set_done(tx, shown.done))
            {
                log::info!("sync: the progress of a link was not stored: {error}");
            }
            on_stage(Stage::Transferring { progress: shown });
        },
        timings,
    )
    .await?;
    let peer_device = host_device(&snapshot.list_payload, &record.host_endpoint);
    finish(
        send,
        join.replica,
        join.keys,
        join.now_ms,
        snapshot,
        record.resume_secret.clone(),
        peer_device,
        trusted,
    )
    .await
}

/// The device key of the main device: the list's entry with the endpoint the link ran on; the
/// endpoint itself when the list does not name it (the key is only kept for the record).
fn host_device(list_payload: &[u8], host_endpoint: &[u8; 32]) -> [u8; 32] {
    postcard::from_bytes::<DeviceList>(list_payload)
        .ok()
        .and_then(|list| {
            list.devices
                .iter()
                .find(|device| &device.endpoint_id == host_endpoint)
                .map(|device| device.device_pubkey)
        })
        .unwrap_or(*host_endpoint)
}
