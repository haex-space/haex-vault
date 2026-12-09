//! The generations and envelopes as stored, their authorization checks, and choosing the keys this device holds.

use super::{
    authorized_by_main, envelope_row, fixed, generation_list_generation, store_own_key, unwrap,
    ContentKey, EnvelopeRecord, GenerationRecord, KeyError,
};
use crate::storage::query::Query;
use crate::sync::device_list::SignedList;
use crate::sync::keys::DeviceKeys;
use crate::sync::signing::Domain;
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

/// A `vault_key_generations` row as read.
#[derive(Debug, Clone)]
pub struct StoredGeneration {
    pub key_id: Vec<u8>,
    pub scope: String,
    pub generation: i64,
    pub created_by: Vec<u8>,
    pub created_at: i64,
    pub device_list_hash: Vec<u8>,
    pub authorization: Vec<u8>,
}

/// A `vault_key_envelopes` row as read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredEnvelope {
    pub key_id: Vec<u8>,
    pub recipient: Vec<u8>,
    pub sender: Vec<u8>,
    pub envelope: String,
    pub device_list_hash: Vec<u8>,
    pub authorization: Vec<u8>,
}

impl StoredGeneration {
    /// Checks that a main device of the referenced valid list authorized this
    /// generation, and returns that list.
    pub fn verify<'a>(
        &self,
        valid: &'a BTreeMap<[u8; 32], SignedList>,
    ) -> Result<&'a SignedList, KeyError> {
        let list_hash: [u8; 32] = fixed(&self.device_list_hash)?;
        let list = valid.get(&list_hash).ok_or(KeyError::UnknownList)?;
        let record = GenerationRecord {
            key_id: fixed(&self.key_id)?,
            scope: &self.scope,
            generation: u64::try_from(self.generation).map_err(|_| KeyError::Malformed)?,
            created_by: fixed(&self.created_by)?,
            created_at: u64::try_from(self.created_at).map_err(|_| KeyError::Malformed)?,
            device_list_hash: list_hash,
        };
        authorized_by_main(Domain::KeyGeneration, &record, &self.authorization, list)?;
        Ok(list)
    }
}

impl StoredEnvelope {
    /// Checks that a main device of the referenced valid list authorized this
    /// envelope for `generation`.
    pub fn verify(
        &self,
        generation: u64,
        valid: &BTreeMap<[u8; 32], SignedList>,
    ) -> Result<(), KeyError> {
        let list_hash: [u8; 32] = fixed(&self.device_list_hash)?;
        let list = valid.get(&list_hash).ok_or(KeyError::UnknownList)?;
        let record = EnvelopeRecord {
            key_id: fixed(&self.key_id)?,
            generation,
            recipient: fixed(&self.recipient)?,
            sender: fixed(&self.sender)?,
            envelope: &self.envelope,
            device_list_hash: list_hash,
        };
        authorized_by_main(Domain::KeyEnvelope, &record, &self.authorization, list)
    }
}

/// Unwraps every authorized envelope addressed to `own` whose key this device
/// does not hold yet, and stores it. Returns how many keys were added.
pub fn unwrap_own_envelopes(
    tx: &mut CrdtTransaction<'_>,
    own: &DeviceKeys,
    valid: &BTreeMap<[u8; 32], SignedList>,
) -> haex_crdt::Result<usize> {
    let generations = load_generations(tx)?;
    let envelopes: Vec<StoredEnvelope> = tx.query_map(
        "SELECT e.key_id, e.recipient, e.sender, e.envelope, e.device_list_hash, e.authorization \
         FROM vault_key_envelopes e \
         WHERE e.recipient = ?1 \
           AND NOT EXISTS (SELECT 1 FROM vault_content_keys_no_sync k WHERE k.key_id = e.key_id)",
        params![own.device_pubkey.as_slice()],
        envelope_row,
    )?;
    let mut added = 0;
    for envelope in envelopes {
        let Some(generation) = generations.iter().find(|g| g.key_id == envelope.key_id) else {
            continue;
        };
        if generation.verify(valid).is_err() {
            continue;
        }
        let generation_number = generation_list_generation(generation)?;
        if envelope.verify(generation_number, valid).is_err() {
            continue;
        }
        let key = match unwrap(&envelope, own) {
            Ok(key) => key,
            Err(error) => {
                log::warn!("sync: an authorized envelope does not open: {error}");
                continue;
            }
        };
        if key.key_id.as_slice() != envelope.key_id.as_slice()
            || key.generation != generation_number
        {
            log::warn!("sync: {}", KeyError::KeyMismatch);
            continue;
        }
        store_own_key(tx, &key)?;
        added += 1;
    }
    Ok(added)
}

/// The key this device holds of the highest generation that is wrapped for no
/// device in `removed` (research R9). `None` when this device holds no key.
pub fn current_key(
    q: &mut impl Query,
    removed: &[[u8; 32]],
) -> haex_crdt::Result<Option<ContentKey>> {
    current_key_for_list(q, removed, None)
}

/// The highest held key issued for `list_hash` whose envelopes do not name a
/// removed device. A same-generation fork can leave two different keys in a
/// replica; preferring the effective list's key avoids selecting a key from
/// the losing fork when both generations are otherwise equal.
pub fn current_key_for_list(
    q: &mut impl Query,
    removed: &[[u8; 32]],
    list_hash: Option<&[u8; 32]>,
) -> haex_crdt::Result<Option<ContentKey>> {
    let mut held: Vec<(Vec<u8>, i64, Vec<u8>)> = if let Some(hash) = list_hash {
        q.query_map(
            "SELECT k.key_id, k.generation, k.key \
             FROM vault_content_keys_no_sync k \
             JOIN vault_key_generations g ON g.key_id = k.key_id \
             WHERE g.device_list_hash = ?1 \
                OR EXISTS (SELECT 1 FROM vault_key_envelopes e \
                           WHERE e.key_id = k.key_id AND e.device_list_hash = ?1) \
             ORDER BY k.generation DESC",
            params![hash.as_slice()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?
    } else {
        q.query_map(
            "SELECT key_id, generation, key FROM vault_content_keys_no_sync \
             ORDER BY generation DESC",
            &[],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?
    };
    // Legacy databases may not have a generation explicitly tied to the current
    // list yet. Fall back to the complete local key set in that case.
    if held.is_empty() && list_hash.is_some() {
        held = q.query_map(
            "SELECT key_id, generation, key FROM vault_content_keys_no_sync \
             ORDER BY generation DESC",
            &[],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
    }
    for (key_id, generation, key) in held {
        let key = Zeroizing::new(key);
        let recipients: Vec<Vec<u8>> = q.query_map(
            "SELECT recipient FROM vault_key_envelopes WHERE key_id = ?1",
            params![key_id],
            |r| r.get(0),
        )?;
        if recipients
            .iter()
            .any(|recipient| removed.iter().any(|r| r.as_slice() == recipient.as_slice()))
        {
            continue;
        }
        return Ok(Some(ContentKey {
            key_id: fixed(&key_id)?,
            generation: u64::try_from(generation).map_err(|_| KeyError::Malformed)?,
            key: Zeroizing::new(fixed(&key)?),
        }));
    }
    Ok(None)
}

/// The keys this device holds besides `current`: up to `limit` of a lower
/// generation, newest first, then up to `limit` of a higher one, which
/// `current_key` skipped for a removed recipient. Presence only listens with
/// them (contracts/nostr-events.md): a device that was away while the key
/// changed still announces itself with a lower one, and one that has not yet
/// heard of a removal with a skipped higher one.
pub fn listening_keys(
    q: &mut impl Query,
    current: &ContentKey,
    limit: usize,
) -> haex_crdt::Result<Vec<Zeroizing<[u8; 32]>>> {
    let generation = i64::try_from(current.generation).map_err(|_| KeyError::Malformed)?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut held: Vec<Vec<u8>> = q.query_map(
        "SELECT key FROM vault_content_keys_no_sync WHERE generation < ?1 \
         ORDER BY generation DESC LIMIT ?2",
        params![generation, limit],
        |r| r.get(0),
    )?;
    held.extend(q.query_map(
        "SELECT key FROM vault_content_keys_no_sync WHERE generation > ?1 \
         ORDER BY generation ASC LIMIT ?2",
        params![generation, limit],
        |r| r.get(0),
    )?);
    held.into_iter()
        .map(|key| {
            let key = Zeroizing::new(key);
            Ok(Zeroizing::new(fixed(&key)?))
        })
        .collect()
}

/// Every stored generation, unchecked.
pub fn load_generations(q: &mut impl Query) -> haex_crdt::Result<Vec<StoredGeneration>> {
    q.query_map(
        "SELECT key_id, scope, generation, created_by, created_at, device_list_hash, \
                authorization \
         FROM vault_key_generations",
        &[],
        |r| {
            Ok(StoredGeneration {
                key_id: r.get(0)?,
                scope: r.get(1)?,
                generation: r.get(2)?,
                created_by: r.get(3)?,
                created_at: r.get(4)?,
                device_list_hash: r.get(5)?,
                authorization: r.get(6)?,
            })
        },
    )
}
