//! The main device's side of a link (spec 024, FR-023 to FR-025, FR-038,
//! research R11, contracts/sync-protocol.md `haex-link/1`).
//!
//! [`run`] is the message exchange on one open stream, so it is testable
//! without a network; [`crate::sync::link::transport`] finds the new
//! installation and opens the stream.
//!
//! Nothing but the proofs crosses before the user decides. After a yes, the
//! new device list is signed but only stored in `pending_links_no_sync`;
//! the snapshot, the wrapped content keys and (for a main device role) the
//! vault secret go over this stream, and only after the new device says it
//! stored everything does the list become part of the vault (FR-025).

use std::future::Future;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::sync::CancellationToken;

use crate::sync::keys::{self, DeviceKeys};
use crate::sync::link::code::{LinkCode, Role, Transcript};
use crate::sync::link::error::LinkError;
use crate::sync::link::path_log::LinkTimings;
use crate::sync::link::pending::{self};
use crate::sync::link::status::LinkProgress;
use crate::sync::link::wire::{AbortReason, LinkMessage};
use crate::sync::outbound::serve_pull;
use crate::sync::progress::Vector;
use crate::sync::replica::Replica;
use crate::sync::wire::{expect_value, write_value, SchemaVersion, Signature};
use crate::sync::wire::{FRAME_LIMIT, HANDSHAKE_FRAME_LIMIT};

mod publication;
mod transfer;

use publication::unwrap_link_error;
pub use publication::{drop_listed, finish_pending, publish};
use transfer::{prepare, Joiner};
pub(super) use transfer::{send_snapshot, store_plan_done, transfer_message, SendSnapshotOptions};

/// What the user decided about the new device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Reject,
    Accept {
        /// Whether the new device also becomes a main device (FR-024).
        as_main: bool,
    },
}

/// What the host reports while it waits for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDevice {
    pub name: String,
}

/// How a link ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Linked { device: [u8; 32], name: String },
    Rejected,
}

/// What the host session needs.
pub struct Host<'a> {
    pub replica: &'a Arc<Replica>,
    pub keys: &'a DeviceKeys,
    pub vault: [u8; 32],
    pub code: &'a LinkCode,
    pub schema: SchemaVersion,
    pub now_ms: u64,
}

/// Runs the host side on `send`/`recv`, the stream to the endpoint
/// `remote_endpoint`. `on_new_device` learns the new device's name once its
/// proof checked out; `decision` resolves when the user answered; `on_progress` learns how far the
/// snapshot has gone over once the user said yes. `timings` collects what the page exchange cost
/// (spec 106, FR-009); the caller writes it to the log when the link ends.
// Each argument is a separate thing the caller supplies: the stream's two halves, who is on the
// other end, the host's data, three observers and the measurement.
#[allow(clippy::too_many_arguments)]
pub async fn run<W, R, F>(
    send: &mut W,
    recv: &mut R,
    remote_endpoint: [u8; 32],
    host: &Host<'_>,
    on_new_device: impl FnOnce(NewDevice),
    decision: F,
    mut on_progress: impl FnMut([u8; 32], LinkProgress),
    timings: &mut LinkTimings,
    cancel: &CancellationToken,
) -> Result<Outcome, LinkError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncRead + Unpin + Send,
    F: Future<Output = Decision>,
{
    let nonce_h = *keys::random_bytes::<32>();
    let hello = LinkMessage::Hello {
        nonce_h,
        endpoint_h: host.keys.endpoint_id,
        device_h: host.keys.device_pubkey,
    };
    write_value(send, &hello, HANDSHAKE_FRAME_LIMIT).await?;

    let LinkMessage::Proof {
        nonce_n,
        endpoint_n,
        device_n,
        vault_device_uuid,
        name,
        schema,
        mac_n,
    } = expect_value(recv, HANDSHAKE_FRAME_LIMIT).await?
    else {
        return Err(LinkError::Protocol("expected a Proof"));
    };
    let transcript = Transcript {
        nonce_h,
        nonce_n,
        endpoint_h: host.keys.endpoint_id,
        endpoint_n,
        device_h: host.keys.device_pubkey,
        device_n,
    };
    if endpoint_n != remote_endpoint || !host.code.verify_proof(Role::Joiner, &transcript, &mac_n) {
        return Err(LinkError::BadProof);
    }
    let mac_h = host.code.proof(Role::Host, &transcript);
    write_value(
        send,
        &LinkMessage::HostProof { mac_h },
        HANDSHAKE_FRAME_LIMIT,
    )
    .await?;
    if schema != host.schema {
        write_value(
            send,
            &LinkMessage::Abort {
                reason: AbortReason::Incompatible,
            },
            HANDSHAKE_FRAME_LIMIT,
        )
        .await?;
        return Err(LinkError::Incompatible);
    }

    on_new_device(NewDevice { name: name.clone() });
    let as_main = match decision.await {
        Decision::Reject => {
            write_value(
                send,
                &LinkMessage::Decision { accepted: false },
                FRAME_LIMIT,
            )
            .await?;
            return Ok(Outcome::Rejected);
        }
        Decision::Accept { as_main } => as_main,
    };

    let joiner = Joiner {
        device: device_n,
        endpoint: endpoint_n,
        vault_device_uuid,
        name: name.clone(),
    };
    let secret = host.code.session_secret(&nonce_h, &nonce_n);
    let prepared = prepare(host, joiner, as_main, *secret).await?;
    write_value(send, &LinkMessage::Decision { accepted: true }, FRAME_LIMIT).await?;
    let trust_sent = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(LinkError::Aborted(AbortReason::Cancelled)),
        result = super::trust::send_trust(send, host.replica) => result,
    };
    if let Err(error) = trust_sent {
        // No `Plan` went out, so the joiner holds no link id to continue with: the record
        // `prepare` stored would only linger as a paused link nobody can resume.
        let (replica, link_id) = (Arc::clone(host.replica), prepared.link_id);
        let _ = tokio::task::spawn_blocking(move || {
            replica.db().write(|tx| pending::delete(tx, &link_id))
        })
        .await;
        return Err(error);
    }

    let replica = Arc::clone(host.replica);
    let mut outbox =
        tokio::task::spawn_blocking(move || serve_pull(&replica, &Vector::new())).await??;
    let progress = LinkProgress {
        done: 0,
        total: outbox.remaining_size(),
    };
    write_value(
        send,
        &LinkMessage::Plan {
            total: progress.total,
            link_id: prepared.link_id,
        },
        FRAME_LIMIT,
    )
    .await?;
    on_progress(prepared.link_id, progress);
    // What a continuation after a break shows and sends on from (spec 106, data-model.md).
    {
        let (replica, link_id, total) =
            (Arc::clone(host.replica), prepared.link_id, progress.total);
        tokio::task::spawn_blocking(move || {
            replica
                .db()
                .write(|tx| pending::set_plan_total(tx, &link_id, total))
        })
        .await??;
    }
    let transfer = LinkMessage::Transfer {
        link_id: prepared.link_id,
        envelopes: prepared.envelopes,
        list_payload: prepared.list_payload,
        list_signature: Signature(prepared.list_signature),
        vault_secret: prepared.vault_secret,
    };
    // The new device says what it stored, and that is what this side shows (spec 106 FR-019): the
    // pages count when they are applied there, not when they were handed to the connection.
    let reply = send_snapshot(
        send,
        recv,
        &mut outbox,
        &transfer,
        progress,
        &mut |link_id, progress| {
            store_plan_done(host.replica, &prepared.link_id, progress.done);
            on_progress(link_id, progress);
        },
        SendSnapshotOptions {
            timings,
            first_exchange: true,
        },
    )
    .await?;
    match reply {
        LinkMessage::Done { link_id } if link_id == prepared.link_id => {}
        LinkMessage::Abort { reason } => return Err(LinkError::Aborted(reason)),
        _ => return Err(LinkError::Protocol("expected Done for this link")),
    }
    publish(host.replica, host.keys, host.vault, &prepared.link_id).await?;
    Ok(Outcome::Linked {
        device: device_n,
        name,
    })
}

#[cfg(test)]
#[path = "attested_link_tests.rs"]
mod attested_link_tests;
#[cfg(test)]
#[path = "host_cut_tests.rs"]
mod cut_tests;
#[cfg(test)]
#[path = "paused_tests.rs"]
mod paused_tests;
#[cfg(test)]
#[path = "progress_sync_tests.rs"]
mod progress_tests;
#[cfg(test)]
#[path = "resume_host_tests.rs"]
mod resume_host_tests;
#[cfg(test)]
#[path = "resume_join_tests.rs"]
mod resume_join_tests;
#[cfg(test)]
#[path = "resume_protocol_tests.rs"]
mod resume_protocol_tests;
#[cfg(test)]
#[path = "resume_test_support.rs"]
pub(super) mod resume_support;
#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "host_trusted_lists_tests.rs"]
mod trusted_lists_tests;
#[cfg(test)]
#[path = "vanishing_joiner.rs"]
mod vanishing_joiner;
