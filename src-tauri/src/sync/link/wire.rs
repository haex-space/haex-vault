//! Messages of `haex-link/1` (contracts/sync-protocol.md, research R11; spec 106 contracts/wire.md).
//!
//! Frames are those of the sync protocol (`u32 BE length ‖ postcard`), with
//! the 64 KiB limit until both proofs checked out and 4 MiB after.

use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroize;

use crate::sync::change::Page;
use crate::sync::content_keys::StoredEnvelope;
use crate::sync::progress::Vector;
use crate::sync::wire::{SchemaVersion, Signature};

/// How long a read after the proofs waits for the other side before the connection counts as lost
/// and the link as paused (spec 106 research R8, contracts/wire.md).
pub const FRAME_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// Why a side ends the link on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbortReason {
    /// The user on the main device declined.
    Rejected,
    /// The two sides' protocol or schema versions differ (FR-029).
    Incompatible,
    /// The user cancelled, or the wait for confirmation ran out.
    Cancelled,
}

/// The private key of the vault identity while it crosses the link. Never
/// printed, wiped when dropped (FR-002).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretBytes(pub [u8; 32]);

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretBytes(..)")
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Every message of `haex-link/1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkMessage {
    /// H → N: the first message; the code counts as used once it is sent.
    Hello {
        nonce_h: [u8; 32],
        endpoint_h: [u8; 32],
        device_h: [u8; 32],
    },
    /// N → H: who N is, with its proof of the code.
    Proof {
        nonce_n: [u8; 32],
        endpoint_n: [u8; 32],
        device_n: [u8; 32],
        /// The device id of N's vault (the origin of its changes), which
        /// the new list names it by.
        vault_device_uuid: Uuid,
        name: String,
        schema: SchemaVersion,
        mac_n: [u8; 32],
    },
    /// H → N: H's proof of the code.
    HostProof { mac_h: [u8; 32] },
    /// H → N: the user's decision, sent after H showed N's name.
    Decision { accepted: bool },
    /// H → N: a page of the snapshot, as in the sync protocol, from
    /// "nothing" for every origin.
    Page(Page),
    /// H → N: after the last page, everything else N needs.
    Transfer {
        link_id: [u8; 32],
        /// Every content key generation, wrapped for N under the new list.
        envelopes: Vec<StoredEnvelope>,
        /// The new device list (canonical bytes), not published yet.
        list_payload: Vec<u8>,
        list_signature: Signature,
        /// Only when the user chose the main device role (FR-038).
        vault_secret: Option<SecretBytes>,
    },
    /// N → H: N stored everything and now waits for the new list.
    Done { link_id: [u8; 32] },
    /// Superseded by [`LinkMessage::ResumeHello`] and [`LinkMessage::ResumeAccept`]; nothing sends
    /// it. Left in place so the variants after it keep their indices.
    Resume {
        link_id: [u8; 32],
        state: String,
        mac: [u8; 32],
    },
    /// Either side: the link ends here.
    Abort { reason: AbortReason },
    /// H → N: right after the accepted decision, how much the pages that follow add up to (the sum
    /// of their changes' `wire_size`), so N can show how far the transfer is, and the id of the
    /// link, which N keeps for a continuation after a break.
    Plan { total: u64, link_id: [u8; 32] },
    /// N → H: the next stored progress value. `page_done` marks the last acknowledgement for the
    /// page just received. A value advances by at most one page, even when storing a group releases
    /// several previously held groups (spec 106 FR-019, SC-007).
    Applied { done: u64, page_done: bool },
    /// H → N: confirms that the main device has shown this progress value.
    AppliedAck { done: u64 },
    /// N → H, on `haex-link-resume/2`: continues the link `link_id` after a break, with what the
    /// vault of N already holds. Replaces the unused [`LinkMessage::Resume`] above, which stays
    /// where it is so that no variant index moves (spec 106, contracts/wire.md).
    ResumeHello {
        link_id: [u8; 32],
        /// Fresh per attempt.
        nonce_n: [u8; 32],
        /// Progress per origin of N's vault: the main device sends what N lacks.
        vector: Vector,
        /// The schema this device will receive the snapshot under.
        schema: crate::sync::wire::SchemaVersion,
        mac_n: [u8; 32],
    },
    /// H → N: accepts the continuation; the pages and the `Transfer` follow as in the first
    /// exchange.
    ResumeAccept {
        /// Fresh per attempt.
        nonce_h: [u8; 32],
        /// What the pages that follow add up to.
        total_remaining: u64,
        /// The schema this device will send the snapshot under.
        schema: crate::sync::wire::SchemaVersion,
        mac_h: [u8; 32],
    },
    /// H → N: right after the accepted decision, and right after `ResumeAccept` on a
    /// continuation, the vault's identity key and every device list it signed, so N can check the
    /// signatures of the snapshot from its first page (spec 118, contracts/link-trust.md).
    Trust {
        vault_pubkey: [u8; 32],
        lists: Vec<crate::sync::device_list::StoredList>,
    },
    /// H → N: a bounded chunk of the serialized trust history. `complete` marks the final chunk.
    TrustChunk {
        vault_pubkey: [u8; 32],
        bytes: Vec<u8>,
        complete: bool,
    },
}

/// Reads the next message of the link. The base timeout detects a silent peer; larger frames get
/// transfer time at 64 KiB/s so a slow but progressing snapshot page does not time out midway.
pub async fn read_message<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> Result<LinkMessage, crate::sync::link::error::LinkError> {
    let transfer_seconds = limit.div_ceil(64 * 1024) as u64;
    let timeout = FRAME_TIMEOUT + std::time::Duration::from_secs(transfer_seconds);
    tokio::time::timeout(
        timeout,
        crate::sync::wire::expect_value::<_, LinkMessage>(reader, limit),
    )
    .await
    .map_err(|_| crate::sync::link::error::LinkError::TimedOut)?
    .map_err(Into::into)
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
