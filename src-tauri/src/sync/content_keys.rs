//! Content keys of the scope "vault" (spec 024, FR-015, research R9).
//!
//! A content key is 32 random bytes with `key_id = SHA-256("haex-key-id/v1" ‖
//! key)[0..16]` and a generation. A generation (`vault_key_generations`) is
//! bound to the device list that issues it and authorized by a main device of
//! that list. The key itself only travels in envelopes (`vault_key_envelopes`):
//! NIP-44 v2 from the issuing main device's device key to each listed device's
//! device key, each envelope authorized as well. A device unwraps its own
//! envelope into the device-local `vault_content_keys_no_sync`.
//!
//! `created_by` and `sender` are data only: a generation or an envelope counts
//! only if its authorization verifies with the key of a device the referenced
//! valid list names as a main device. So no linked device can issue either.
//!
//! In spec 024 the key seals the device names in the device list and derives
//! the presence mailbox (R7).

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::sync::device_list::SignedList;
use crate::sync::keys::{random_bytes, DeviceKeys};
use crate::sync::signing::Domain;

mod envelope;
mod stored;

use crate::sync::row_ids::row_id_sql;
use envelope::{
    authorized_by_main, envelope_row, generation_list_generation, store_own_key, to_i64, unwrap,
};
pub(crate) use envelope::{fixed, sign, wrap};
pub use stored::{
    current_key, current_key_for_list, listening_keys, load_generations, unwrap_own_envelopes,
    StoredEnvelope, StoredGeneration,
};

/// The scope of every content key in spec 024.
pub const SCOPE_VAULT: &str = "vault";

const NONCE_LEN: usize = 24;

/// One generation of the content key.
pub struct ContentKey {
    pub key_id: [u8; 16],
    pub generation: u64,
    pub key: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for ContentKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContentKey")
            .field("key_id", &crate::sync::keys::hex(&self.key_id))
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

impl ContentKey {
    /// A fresh key of `generation`.
    pub fn generate(generation: u64) -> Self {
        let key = random_bytes::<32>();
        Self {
            key_id: key_id(&key),
            generation,
            key,
        }
    }
}

/// `SHA-256("haex-key-id/v1" ‖ key)[0..16]`.
pub fn key_id(key: &[u8; 32]) -> [u8; 16] {
    let digest: [u8; 32] = Sha256::new()
        .chain_update(b"haex-key-id/v1")
        .chain_update(key)
        .finalize()
        .into();
    digest[..16].try_into().expect("16 of 32 bytes")
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyError {
    #[error("the referenced device list is not valid")]
    UnknownList,
    #[error("no main device of the referenced list authorized this")]
    Unauthorized,
    #[error("a stored value has the wrong length")]
    Malformed,
    #[error("the envelope cannot be opened: {0}")]
    Envelope(String),
    #[error("the envelope holds another key than its row names")]
    KeyMismatch,
    #[error("the sealed name cannot be opened")]
    SealedName,
}

impl From<KeyError> for haex_crdt::Error {
    fn from(err: KeyError) -> Self {
        haex_crdt::Error::consumer(err)
    }
}

/// The canonical record a generation's authorization signs.
#[derive(Serialize)]
struct GenerationRecord<'a> {
    key_id: [u8; 16],
    scope: &'a str,
    generation: u64,
    created_by: [u8; 32],
    created_at: u64,
    device_list_hash: [u8; 32],
}

/// The canonical record an envelope's authorization signs.
#[derive(Serialize)]
pub(crate) struct EnvelopeRecord<'a> {
    pub(crate) key_id: [u8; 16],
    pub(crate) generation: u64,
    pub(crate) recipient: [u8; 32],
    pub(crate) sender: [u8; 32],
    pub(crate) envelope: &'a str,
    pub(crate) device_list_hash: [u8; 32],
}

/// What an envelope carries.
#[derive(Serialize, Deserialize)]
struct EnvelopeContent {
    scope: String,
    generation: u64,
    key_id: String,
    key: String,
}

/// Issues generation `key` for the devices of `list`: stores the authorized
/// generation, one authorized envelope per listed device and, since the issuer
/// is listed too, the issuer's own unwrapped key. `issuer` must be a main
/// device of `list`.
pub fn issue_generation(
    tx: &mut CrdtTransaction<'_>,
    key: &ContentKey,
    list: &SignedList,
    issuer: &DeviceKeys,
    created_at: u64,
) -> haex_crdt::Result<()> {
    let record = GenerationRecord {
        key_id: key.key_id,
        scope: SCOPE_VAULT,
        generation: key.generation,
        created_by: issuer.device_pubkey,
        created_at,
        device_list_hash: list.hash,
    };
    let authorization = sign(Domain::KeyGeneration, &record, &issuer.device_secret)?;
    tx.execute(
        "INSERT OR IGNORE INTO vault_key_generations \
           (key_id, scope, generation, created_by, created_at, device_list_hash, authorization) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            key.key_id.as_slice(),
            SCOPE_VAULT,
            to_i64(key.generation)?,
            issuer.device_pubkey.as_slice(),
            to_i64(created_at)?,
            list.hash.as_slice(),
            authorization.as_slice(),
        ],
    )?;
    for device in &list.list.devices {
        let envelope = wrap(key, issuer, &device.device_pubkey)?;
        let record = EnvelopeRecord {
            key_id: key.key_id,
            generation: key.generation,
            recipient: device.device_pubkey,
            sender: issuer.device_pubkey,
            envelope: &envelope,
            device_list_hash: list.hash,
        };
        let authorization = sign(Domain::KeyEnvelope, &record, &issuer.device_secret)?;
        tx.execute(
            concat!(
                "INSERT OR IGNORE INTO vault_key_envelopes \
                   (id, key_id, recipient, sender, envelope, device_list_hash, authorization) \
                 VALUES (",
                row_id_sql!("vault_key_envelopes", "?1, ?2"),
                ", ?1, ?2, ?3, ?4, ?5, ?6)"
            ),
            params![
                key.key_id.as_slice(),
                device.device_pubkey.as_slice(),
                issuer.device_pubkey.as_slice(),
                envelope,
                list.hash.as_slice(),
                authorization.as_slice(),
            ],
        )?;
    }
    if list.list.device(&issuer.device_pubkey).is_some() {
        store_own_key(tx, key)?;
    }
    Ok(())
}

#[path = "content_keys_names.rs"]
mod names;
pub use names::{open_name, seal_name, sealed_name_key_id};

#[cfg(test)]
#[path = "content_keys_tests.rs"]
mod tests;
