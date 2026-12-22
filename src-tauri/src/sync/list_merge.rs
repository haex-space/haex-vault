//! Merging device lists of one generation (spec 024, FR-043, FR-005, research R8).
//!
//! Two main devices that change the device list at the same time each sign a list of the
//! same generation. Every device takes the one with the smallest hash as effective; a main
//! device that sees more than one then publishes a merged list of the next generation: the
//! effective list with its removals, plus the devices the other lists added
//! ([`device_list::merge_next`]). Removals of a losing list do not count (FR-005). Every
//! content key generation this device holds is wrapped for every device of the merged list
//! that lacks it (FR-015).
//!
//! Lists of the top generation that differ in neither devices nor removals need no merge:
//! two main devices that merged the same fork publish exactly such lists, and merging those
//! again would make them merge forever.

use std::collections::BTreeSet;

use haex_crdt::rusqlite::params;

use crate::storage::query::Query;
use crate::sync::content_keys;
use crate::sync::device_list::{self, SignedList};
use crate::sync::envelopes;
use crate::sync::keys::{self, DeviceKeys};
use crate::sync::replica::Replica;

/// Publishes a merged list when this main device sees lists of the top generation that
/// differ. Returns whether it published one.
pub fn merge_forks(
    replica: &Replica,
    own: &DeviceKeys,
    vault: [u8; 32],
    now_ms: u64,
) -> haex_crdt::Result<bool> {
    crate::sync::column_signer::write_and_reload(replica.db(), |tx| {
        let Some(secret) = keys::vault_secret(tx)? else {
            return Ok(false);
        };
        let valid = device_list::valid_lists(&device_list::load_all(tx)?, &vault);
        let Some(effective) = device_list::effective(&valid) else {
            return Ok(false);
        };
        if !effective.list.is_main(&own.device_pubkey) {
            return Ok(false);
        }
        let others: Vec<&SignedList> = valid
            .values()
            .filter(|s| s.list.generation == effective.list.generation)
            .filter(|s| members(s) != members(effective))
            .collect();
        if others.is_empty() {
            return Ok(false);
        }
        // A key the other list's issuer made may have arrived with it: open it before wrapping.
        content_keys::unwrap_own_envelopes(tx, own, &valid)?;
        let next = device_list::merge_next(effective, &others, own.device_pubkey, now_ms);
        next.check_structure().map_err(haex_crdt::Error::consumer)?;
        let merged = device_list::sign_list(next, &secret).map_err(haex_crdt::Error::consumer)?;
        device_list::insert(tx, &merged)?;
        crate::contacts::card::own_card::refresh_quietly(tx);

        let held = envelopes::held_keys(tx)?;
        for device in &merged.list.devices {
            for key in &held {
                if !has_envelope(tx, &key.key_id, &device.device_pubkey)? {
                    let wrapped = envelopes::envelopes_for(
                        std::slice::from_ref(key),
                        &merged,
                        own,
                        &device.device_pubkey,
                    )?;
                    envelopes::insert_envelopes(tx, &wrapped)?;
                }
            }
        }
        Ok(true)
    })
}

/// What a merge compares: the devices a list names and the devices it removes.
fn members(list: &SignedList) -> (BTreeSet<[u8; 32]>, BTreeSet<[u8; 32]>) {
    (
        list.list.devices.iter().map(|d| d.device_pubkey).collect(),
        list.list.removed.iter().map(|r| r.device_pubkey).collect(),
    )
}

/// Whether `recipient` has an envelope of the key `key_id`.
fn has_envelope(
    q: &mut impl Query,
    key_id: &[u8; 16],
    recipient: &[u8; 32],
) -> haex_crdt::Result<bool> {
    let found: Option<i64> = q.query_row(
        "SELECT 1 FROM vault_key_envelopes WHERE key_id = ?1 AND recipient = ?2",
        params![key_id.as_slice(), recipient.as_slice()],
        |r| r.get(0),
    )?;
    Ok(found.is_some())
}

#[cfg(test)]
#[path = "list_merge_tests.rs"]
mod tests;
