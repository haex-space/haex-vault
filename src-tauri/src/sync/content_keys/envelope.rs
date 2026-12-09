//! Wrapping and unwrapping envelopes, signing records and the byte helpers they use.

use super::{
    key_id, ContentKey, EnvelopeContent, KeyError, StoredEnvelope, StoredGeneration, SCOPE_VAULT,
};
use crate::sync::device_list::SignedList;
use crate::sync::keys::DeviceKeys;
use crate::sync::signing::{self, Domain};
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use nostr::nips::nip44;
use serde::Serialize;
use zeroize::Zeroizing;

/// Serializes the vault content key and its metadata into a JSON payload and
/// encrypts it for `recipient` with NIP-44 v2 using the sender's device secret.
pub(crate) fn wrap(
    key: &ContentKey,
    sender: &DeviceKeys,
    recipient: &[u8; 32],
) -> haex_crdt::Result<String> {
    let content = serde_json::to_string(&EnvelopeContent {
        scope: SCOPE_VAULT.to_string(),
        generation: key.generation,
        key_id: crate::sync::keys::hex(&key.key_id),
        key: crate::sync::keys::hex(key.key.as_slice()),
    })
    .expect("an envelope content always serializes");
    let content = Zeroizing::new(content);
    let secret = nostr_secret(&sender.device_secret)?;
    let recipient = nostr::key::PublicKey::from_slice(recipient)
        .map_err(|e| KeyError::Envelope(e.to_string()))?;
    nip44::encrypt(&secret, &recipient, content.as_bytes(), nip44::Version::V2)
        .map_err(|e| KeyError::Envelope(e.to_string()).into())
}

/// Decrypts an envelope with this device's secret and decodes its content key,
/// checking the vault scope and that the payload's key id matches the key.
/// The caller must verify authorization and match the key to the stored row.
pub(super) fn unwrap(envelope: &StoredEnvelope, own: &DeviceKeys) -> haex_crdt::Result<ContentKey> {
    let secret = nostr_secret(&own.device_secret)?;
    let sender = nostr::key::PublicKey::from_slice(&envelope.sender)
        .map_err(|e| KeyError::Envelope(e.to_string()))?;
    let plaintext = Zeroizing::new(
        nip44::decrypt_to_bytes(&secret, &sender, envelope.envelope.as_bytes())
            .map_err(|e| KeyError::Envelope(e.to_string()))?,
    );
    let content: EnvelopeContent =
        serde_json::from_slice(&plaintext).map_err(|e| KeyError::Envelope(e.to_string()))?;
    let key = Zeroizing::new(content.key);
    let key: [u8; 32] = fixed(&from_hex(&key)?)?;
    let key = Zeroizing::new(key);
    if content.scope != SCOPE_VAULT || from_hex(&content.key_id)? != key_id(&key) {
        return Err(KeyError::KeyMismatch.into());
    }
    Ok(ContentKey {
        key_id: key_id(&key),
        generation: content.generation,
        key,
    })
}

/// Stores an unwrapped key in device-local storage, leaving an existing row
/// with the same key id unchanged. Rows are never deleted: encrypted folders
/// (spec 048, `files::encrypted::vault_keys`) unwrap their folder key with the
/// generation they were made under, however old it is.
pub(super) fn store_own_key(
    tx: &mut CrdtTransaction<'_>,
    key: &ContentKey,
) -> haex_crdt::Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO vault_content_keys_no_sync (key_id, generation, key) \
         VALUES (?1, ?2, ?3)",
        params![
            key.key_id.as_slice(),
            to_i64(key.generation)?,
            key.key.as_slice()
        ],
    )?;
    Ok(())
}

pub(super) fn envelope_row(
    r: &haex_crdt::rusqlite::Row<'_>,
) -> haex_crdt::rusqlite::Result<StoredEnvelope> {
    Ok(StoredEnvelope {
        key_id: r.get(0)?,
        recipient: r.get(1)?,
        sender: r.get(2)?,
        envelope: r.get(3)?,
        device_list_hash: r.get(4)?,
        authorization: r.get(5)?,
    })
}

pub(super) fn generation_list_generation(generation: &StoredGeneration) -> Result<u64, KeyError> {
    u64::try_from(generation.generation).map_err(|_| KeyError::Malformed)
}

/// Verifies `signature` over `record` with each main device of `list` in turn.
pub(super) fn authorized_by_main<T: Serialize>(
    domain: Domain,
    record: &T,
    signature: &[u8],
    list: &SignedList,
) -> Result<(), KeyError> {
    let signature: [u8; 64] = fixed(signature)?;
    let bytes = signing::canonical(record).map_err(|_| KeyError::Malformed)?;
    let authorized = list
        .list
        .devices
        .iter()
        .filter(|device| device.role == crate::sync::device_list::Role::Main)
        .any(|device| signing::verify(domain, &bytes, &signature, &device.device_pubkey).is_ok());
    if authorized {
        Ok(())
    } else {
        Err(KeyError::Unauthorized)
    }
}

pub(crate) fn sign<T: Serialize>(
    domain: Domain,
    record: &T,
    secret: &[u8; 32],
) -> haex_crdt::Result<[u8; 64]> {
    let bytes = signing::canonical(record).map_err(haex_crdt::Error::consumer)?;
    signing::sign(domain, &bytes, secret).map_err(haex_crdt::Error::consumer)
}

pub(super) fn nostr_secret(secret: &[u8; 32]) -> Result<nostr::key::SecretKey, KeyError> {
    nostr::key::SecretKey::from_slice(secret).map_err(|e| KeyError::Envelope(e.to_string()))
}

pub(crate) fn fixed<const N: usize>(bytes: &[u8]) -> Result<[u8; N], KeyError> {
    bytes.try_into().map_err(|_| KeyError::Malformed)
}

pub(super) fn from_hex(hex: &str) -> Result<Vec<u8>, KeyError> {
    if !hex.is_ascii() || !hex.len().is_multiple_of(2) {
        return Err(KeyError::Malformed);
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| KeyError::Malformed))
        .collect()
}

pub(super) fn to_i64(value: u64) -> haex_crdt::Result<i64> {
    i64::try_from(value).map_err(|_| haex_crdt::Error::consumer("value beyond i64"))
}
