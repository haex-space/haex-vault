//! Where the grace record and the applied markers live (spec 105, contracts/preferences.md).
//!
//! Both are vault preferences, synced like the server lists: `sync.servers.grace` holds the record
//! of the relays removed recently, `sync.servers.applied.<device>` the hash of the lists one device
//! runs on. The decisions on top of them are in [`crate::sync::servers_grace`].

use haex_crdt::CrdtTransaction;

use crate::storage::preferences::{self, PrefScope};
use crate::storage::query::Query;
use crate::sync::device_list;
use crate::sync::keys::hex;
use crate::sync::servers::{self, is_iroh_relay, is_nostr_relay, ServerConfig};
use crate::sync::servers_grace::{
    config_hash, record_change, Grace, PhasedOut, RelayKind, MAX_RELAYS,
};

/// Preference key of the grace record. Value: a JSON object, see [`Grace`].
pub(crate) const PREF_GRACE: &str = "sync.servers.grace";

/// Prefix of a device's applied marker; the device's public key in lowercase hex follows.
const PREF_APPLIED_PREFIX: &str = "sync.servers.applied.";

/// The key of the marker `device_pubkey` writes.
pub(crate) fn marker_key(device_pubkey: &[u8; 32]) -> String {
    format!("{PREF_APPLIED_PREFIX}{}", hex(device_pubkey))
}

/// The stored record. A record that does not decode reads as none and is logged; entries that are
/// no server of their kind are dropped.
pub(crate) fn read_grace(q: &mut impl Query) -> haex_crdt::Result<Option<Grace>> {
    let Some(raw) = preferences::get(q, PrefScope::Vault, PREF_GRACE)? else {
        return Ok(None);
    };
    match serde_json::from_str::<Grace>(&raw) {
        Ok(mut grace) => {
            grace.nostr.retain(|url| is_nostr_relay(url));
            grace.iroh.retain(|url| is_iroh_relay(url));
            Ok(Some(grace))
        }
        Err(error) => {
            log::warn!("sync: {PREF_GRACE} does not decode, reading it as none: {error}");
            Ok(None)
        }
    }
}

/// Stores `grace`, at most [`MAX_RELAYS`] entries per list.
pub(crate) fn write_grace(tx: &mut CrdtTransaction<'_>, grace: &Grace) -> haex_crdt::Result<()> {
    let mut grace = grace.clone();
    grace.nostr.truncate(MAX_RELAYS);
    grace.iroh.truncate(MAX_RELAYS);
    let json = serde_json::to_string(&grace)
        .map_err(|error| haex_crdt::Error::consumer(error.to_string()))?;
    preferences::insert_or_update(tx, PrefScope::Vault, PREF_GRACE, &json)?;
    Ok(())
}

/// Removes the record.
pub(crate) fn clear_grace(tx: &mut CrdtTransaction<'_>) -> haex_crdt::Result<()> {
    preferences::delete(tx, PrefScope::Vault, PREF_GRACE)?;
    Ok(())
}

/// Stores the lists the person chose and, when the change removes or switches off a relay while
/// other devices could still be on the old lists, the grace record for it.
///
/// `others` are the other devices of the effective device list: with none, nobody can be left
/// behind, and a vault of one device (or one just being set up) keeps no record. A change that
/// removes nothing leaves the stored record alone.
pub(crate) fn store_change(
    tx: &mut CrdtTransaction<'_>,
    config: &ServerConfig,
    own: Option<&[u8; 32]>,
    now_ms: u64,
) -> haex_crdt::Result<()> {
    let before = servers::read(tx)?;
    let existing = read_grace(tx)?;
    let has_others = device_list::effective_devices(tx)?
        .iter()
        .any(|(device, _)| Some(device) != own);
    servers::write(tx, config)?;
    if !has_others {
        return Ok(());
    }
    if let Some(record) = record_change(&before, config, existing.as_ref(), now_ms) {
        write_grace(tx, &record)?;
    }
    Ok(())
}

/// The relays that are being phased out right now and when that ends, or `None` when no record is
/// live: the date has not passed, not every other device applied the lists (`own` unknown reads as
/// not applied), and a relay of the record is outside the person's lists.
pub(crate) fn live_phased_out(
    q: &mut impl Query,
    own: Option<&[u8; 32]>,
    now_ms: u64,
) -> haex_crdt::Result<Option<(u64, PhasedOut)>> {
    let Some(record) = read_grace(q)? else {
        return Ok(None);
    };
    let config = servers::read(q)?;
    let all_applied = match own {
        Some(own) => applied_by_others(q, &config, own)?.0,
        None => false,
    };
    if !record.is_live(&config, now_ms, all_applied) {
        return Ok(None);
    }
    Ok(Some((record.ends_ms, record.phased_out(&config))))
}

/// Ends the grace period of one relay: takes `url` out of the record, and removes the record when
/// no relay outside the person's lists is left in it. `false` when `url` is not being phased out,
/// and nothing changes.
pub(crate) fn end_relay(
    tx: &mut CrdtTransaction<'_>,
    kind: RelayKind,
    url: &str,
) -> haex_crdt::Result<bool> {
    let Some(record) = read_grace(tx)? else {
        return Ok(false);
    };
    let config = servers::read(tx)?;
    if !record
        .phased_out(&config)
        .of(kind)
        .iter()
        .any(|entry| entry == url)
    {
        return Ok(false);
    }
    let next = record.without(kind, url);
    if next.phased_out(&config).is_empty() {
        clear_grace(tx)?;
    } else {
        write_grace(tx, &next)?;
    }
    Ok(true)
}

/// Whether every other device the effective list names runs on `config`'s lists, and whether
/// there is one at all. A device runs on them when its marker holds their hash; a device without
/// a marker has not applied them. `own` and removed devices do not count; with no other device
/// the answer is `(true, false)`.
pub(crate) fn applied_by_others(
    q: &mut impl Query,
    config: &ServerConfig,
    own: &[u8; 32],
) -> haex_crdt::Result<(bool, bool)> {
    let hash = config_hash(config);
    let (mut all, mut any) = (true, false);
    for (device, _) in device_list::effective_devices(q)? {
        if &device == own {
            continue;
        }
        any = true;
        let marker = preferences::get(q, PrefScope::Vault, &marker_key(&device))?;
        all &= marker.as_deref() == Some(hash.as_str());
    }
    Ok((all, any))
}

/// Writes this device's marker when it differs from the stored one; whether it wrote.
pub(crate) fn write_marker(
    tx: &mut CrdtTransaction<'_>,
    own: &[u8; 32],
    hash: &str,
) -> haex_crdt::Result<bool> {
    let key = marker_key(own);
    if preferences::get(tx, PrefScope::Vault, &key)?.as_deref() == Some(hash) {
        return Ok(false);
    }
    preferences::insert_or_update(tx, PrefScope::Vault, &key, hash)?;
    Ok(true)
}

#[cfg(test)]
#[path = "servers_grace_store_tests.rs"]
mod tests;
