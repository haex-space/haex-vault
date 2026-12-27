//! The mutual handshake of `haex-sync/1` (contracts/sync-protocol.md §1,
//! FR-009, FR-029, FR-030, research R6, R14).
//!
//! The accepting side A opens the first stream:
//!
//! ```text
//! A → D  Challenge { v, nonce_a, endpoint_a, list, schema }
//! D → A  DeviceListPush*   (when D's effective list ranks before A's)
//! D → A  Response { device_d, vault, nonce_d, schema, list, sig_d }
//! A → D  DeviceListPush*   (when A's effective list ranks before D's)
//! A → D  Accept { device_a, schema, list, sig_a } | Reject { code }
//! ```
//!
//! Each side signs `lp(nonce_a) ‖ lp(nonce_d) ‖ lp(own endpoint) ‖ lp(other
//! endpoint) ‖ lp(vault)` with its device key. The other endpoint is the
//! connection's `remote_id()`, so a signature only verifies for the
//! endpoint the connection really comes from. A pushed list travels with
//! its base lists and is stored once it checks out; only then does each
//! side look the other up in its effective list: listed with exactly this
//! endpoint, never removed. Before `Accept` nothing but device lists and the
//! two version states flows; each side hands the other's `schema` to its
//! `on_schema` callback before it decides, also when it then refuses (spec 059).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use tokio::io::AsyncWrite;
use uuid::Uuid;

use crate::identity::{haex_migration_source, HAEX_TRIGGER_VERSION};

/// Device-local migrations do not change the replicated schema, so an older peer can safely
/// exchange CRDT rows with this build. Keep their names here rather than making the handshake
/// require identical local-only UI state on every device.
const PEER_NEUTRAL_MIGRATIONS: &[&str] = &["0078_contacts_kept_apart"];
use crate::sync::device_list::{self, Role, SignedList};
use crate::sync::keys::DeviceKeys;
use crate::sync::problems::Problem;
use crate::sync::signing::{self, lp, Domain};
use crate::sync::wire::{
    write_frame, ListRef, Message, RejectCode, SchemaVersion, HANDSHAKE_FRAME_LIMIT,
    PROTOCOL_VERSION,
};

mod accept;
mod dial;
mod list_exchange;

pub use accept::accept;
pub(crate) use accept::accept_with;
pub use dial::dial;
pub(crate) use dial::dial_with;
use list_exchange::{
    effective_ref, list_ref, load_lists, push_if_better, read_pushes_until, store_pushed,
};

/// Called with the tables a handshake changed.
pub(crate) type OnApplied = Arc<dyn Fn(BTreeSet<String>) + Send + Sync>;

/// Most device lists a side may push in one handshake.
const MAX_PUSHED_LISTS: usize = 64;

/// This device as it presents itself.
pub struct Local<'a> {
    pub keys: &'a DeviceKeys,
    pub vault: [u8; 32],
    pub schema: SchemaVersion,
}

/// The device on the other end, as the effective list names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub device_pubkey: [u8; 32],
    pub endpoint_id: [u8; 32],
    pub vault_device_uuid: Uuid,
    pub role: Role,
    /// The effective list both sides hold after the handshake.
    pub list: ListRef,
}

/// Why a handshake ended without a peer.
#[derive(Debug, thiserror::Error)]
pub enum HandshakeError {
    #[error("this device refused the peer: {0:?}")]
    Refused(RejectCode),
    #[error("the peer refused this device: {0:?}")]
    RefusedByPeer(RejectCode),
    /// A device that proved its key and belongs to this vault, with which
    /// this device must not sync for now (FR-029, FR-030).
    #[error("sync with a device is halted: {}", .problem.as_str())]
    Halted { problem: Problem, device: [u8; 32] },
    #[error("handshake protocol violation: {0}")]
    Protocol(&'static str),
    #[error("this device holds no valid device list")]
    NoDeviceList,
    #[error(transparent)]
    Wire(#[from] crate::sync::wire::WireError),
    #[error(transparent)]
    Crdt(#[from] haex_crdt::Error),
    #[error("a database task failed: {0}")]
    Join(#[from] tokio::task::JoinError),
    #[error(transparent)]
    Signing(#[from] signing::SigningError),
}

/// The schema this build syncs with: all three must match (FR-029).
pub fn local_schema() -> SchemaVersion {
    let migrations = haex_crdt::MigrationSource::list_migrations(&*haex_migration_source())
        .map(|names| {
            names
                .iter()
                .filter(|name| !PEER_NEUTRAL_MIGRATIONS.contains(&name.as_str()))
                .count()
        })
        .unwrap_or(0);
    SchemaVersion {
        protocol: u32::from(PROTOCOL_VERSION),
        haex_migration: u32::try_from(migrations).unwrap_or(u32::MAX),
        crdt_trigger: u32::try_from(HAEX_TRIGGER_VERSION).unwrap_or(0),
    }
}

/// The error for a refusal of `code` toward a peer whose key is verified:
/// version and duplicate refusals halt sync with that device when the
/// effective list of `lists` names it, the rest are plain refusals. A halted
/// device gets a stored problem and a notice to the view, which a key the list
/// does not name must never cause: anyone can make one.
fn halted(
    code: RejectCode,
    device: [u8; 32],
    lists: &BTreeMap<[u8; 32], SignedList>,
) -> HandshakeError {
    let listed = device_list::effective(lists).is_some_and(|e| e.list.device(&device).is_some());
    match code {
        RejectCode::Incompatible if listed => HandshakeError::Halted {
            problem: Problem::IncompatibleVersion,
            device,
        },
        RejectCode::Duplicate if listed => HandshakeError::Halted {
            problem: Problem::Duplicate,
            device,
        },
        code => HandshakeError::Refused(code),
    }
}

/// The signed bytes, `own` being the signer's endpoint.
fn transcript(
    nonce_a: &[u8; 32],
    nonce_d: &[u8; 32],
    own: &[u8; 32],
    other: &[u8; 32],
    vault: &[u8; 32],
) -> Vec<u8> {
    [lp(nonce_a), lp(nonce_d), lp(own), lp(other), lp(vault)].concat()
}

fn sign(local: &Local<'_>, transcript: &[u8]) -> Result<[u8; 64], HandshakeError> {
    Ok(signing::sign(
        Domain::DeviceAuth,
        transcript,
        &local.keys.device_secret,
    )?)
}

/// Looks the peer up in the effective list. The peer proved its device key
/// before this runs, so a key the list names with another endpoint (or one
/// that shares its device id with another key) is a duplicate, not a
/// stranger.
fn admit(
    lists: &BTreeMap<[u8; 32], SignedList>,
    device: &[u8; 32],
    endpoint: &[u8; 32],
    local: &Local<'_>,
) -> Result<Peer, RejectCode> {
    if device == &local.keys.device_pubkey || endpoint == &local.keys.endpoint_id {
        return Err(RejectCode::Duplicate);
    }
    let effective = device_list::effective(lists).ok_or(RejectCode::NotOnList)?;
    // Only the effective list's own (carried-forward) removals are final; a
    // same-generation fork that lost the tie-break (FR-005, FR-043) does not
    // get a say in who stays removed.
    if effective.list.removes(device) {
        return Err(RejectCode::Removed);
    }
    let entry = effective.list.device(device).ok_or(RejectCode::NotOnList)?;
    if &entry.endpoint_id != endpoint || device_list::uuid_conflicts(lists).contains(device) {
        return Err(RejectCode::Duplicate);
    }
    Ok(Peer {
        device_pubkey: *device,
        endpoint_id: *endpoint,
        vault_device_uuid: entry.vault_device_uuid,
        role: entry.role,
        list: list_ref(effective),
    })
}

/// Sends `Reject` and fails with the matching error for `device`, whose
/// signature this side already checked unless `code` says it did not.
async fn refuse<W: AsyncWrite + Unpin>(
    send: &mut W,
    code: RejectCode,
    device: &[u8; 32],
    lists: &BTreeMap<[u8; 32], SignedList>,
) -> Result<Peer, HandshakeError> {
    write_frame(send, &Message::Reject { code }, HANDSHAKE_FRAME_LIMIT).await?;
    Err(halted(code, *device, lists))
}

#[cfg(test)]
#[path = "handshake_schema_tests.rs"]
mod schema_tests;

#[cfg(test)]
#[path = "handshake_refusal_tests.rs"]
mod refusal_tests;
#[cfg(test)]
#[path = "handshake_tests.rs"]
mod tests;
