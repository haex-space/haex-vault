//! The signature provider of a vault (spec 118, contracts/column-signature.md).
//!
//! haex-crdt signs every column a store writes and refuses every remote change without a valid
//! signature. [`DeviceSigner`] signs with this installation's device key and accepts a change
//! only when a device of the vault signed it:
//!
//! - the devices of the effective device list, and the own key, are trusted;
//! - a column the signer wrote is signed as format `0x01`, a column another device wrote as `0x02`,
//!   "vouched for by the signer" (US4, research R12); the first needs the signer to be the author,
//!   the second needs it not to be;
//! - a removed device is trusted up to its `limit_hlc`, and invalid after it;
//! - any other key is unknown, and the crate holds its changes until a list names it;
//! - pre-0.6 changes without a verifiable author key cannot be re-signed as remote changes.
//!
//! The bootstrap hook sets the key and the first signers, before the crate signs anything
//! (FR-015). The sync code reaches the provider of an open vault through [`DeviceSigner::of`] and
//! reloads it with [`refresh`] when the device lists may have changed.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};

use haex_crdt::{
    compare_hlc_strings, AuthorId, CrdtTransaction, Database, SignatureProvider, Verdict,
};
use serde_json::Value as JsonValue;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::storage::query::{self, Query};
use crate::sync::device_list::StoredList;
use crate::sync::keys::{self, DeviceKeys};
use crate::sync::signing::{self, Domain};

mod signers;

pub use signers::{Signer, Signers};

/// The format byte of a column signature by the device that wrote the column.
pub const FORMAT_V1: u8 = 0x01;

/// The format byte of a column signature by a device that did not write the column: it vouches
/// for the value, with the timestamp of its author (US4, research R12).
pub const FORMAT_V2: u8 = 0x02;

/// Format byte, x-only public key and BIP-340 signature.
pub const SIGNATURE_LEN: usize = 1 + 32 + 64;

/// The HLC haex-crdt gives the default of a column an `ALTER TABLE ... ADD COLUMN` added, on every
/// row the table already holds. It is older than any real write so that a value a device wrote
/// wins over the default. No device wrote it: its node part `1` only reads as a device uuid
/// (`01000000-0000-0000-0000-000000000000`), which no list names. A trusted device vouches for it
/// as for a value of another author, without an author to look up.
pub const ADDED_COLUMN_BASELINE_HLC: &str = "0/1";

/// The provider haex-vault configures for every vault. Clones share one state.
#[derive(Clone, Default)]
pub struct DeviceSigner {
    state: Arc<RwLock<State>>,
}

#[derive(Default)]
struct State {
    own: Option<OwnKey>,
    signers: Signers,
    has_effective_list: bool,
    /// The installation whose device key the bootstrap of this open created: it had none in
    /// this vault before, which is how genesis tells a copied vault file (spec 024 FR-006).
    created_for: Option<Uuid>,
    /// The vault device uuid of the store this provider belongs to, set by the bootstrap hook.
    device: Option<Uuid>,
    /// A signer change still needs to retry held groups. Keep this set when a retry errors so a
    /// later refresh can make another attempt even though the signer map is already current.
    held_retry_pending: bool,
    /// During the one-time legacy repair, only an intact 0x01 signature by this device whose HLC
    /// belongs to another device is repairable. Other invalid values stay held.
    repair_legacy_claims_only: bool,
}

struct OwnKey {
    secret: Zeroizing<[u8; 32]>,
    pubkey: [u8; 32],
}

/// The lists a host sent hold no list the vault key signed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("no device list the vault key signed")]
pub struct NoValidList;

type Registry = Mutex<HashMap<Uuid, Weak<RwLock<State>>>>;

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(Registry::default)
}

impl DeviceSigner {
    /// A provider without a key; it signs nothing until [`Self::load`] ran.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the own key and the signers the stored device lists name. A store without a valid
    /// list trusts the own key alone.
    pub fn load(&self, q: &mut impl Query, keys: &DeviceKeys) -> haex_crdt::Result<()> {
        let stored = signers::from_store(q)?;
        let mut state = self.write();
        state.own = Some(OwnKey {
            secret: keys.device_secret.clone(),
            pubkey: keys.device_pubkey,
        });
        state.has_effective_list = stored.is_some();
        state.signers = stored.unwrap_or_default();
        Ok(())
    }

    /// Replaces the signers with those of the stored device lists. Keeps the current ones while
    /// the store holds no valid list yet, as a new device does before its snapshot arrives.
    /// Returns whether the signers changed.
    pub fn reload(&self, q: &mut impl Query) -> haex_crdt::Result<bool> {
        let Some(stored) = signers::from_store(q)? else {
            return Ok(false);
        };
        Ok(self.replace(stored, true))
    }

    /// Whether this device is an active signer on the current effective list.
    pub fn own_is_trusted(&self) -> bool {
        let state = self.read();
        state
            .own
            .as_ref()
            .is_some_and(|own| matches!(state.signers.get(&own.pubkey), Some(Signer::Trusted)))
    }

    /// Runs a repair pass with a verifier that rejects only intact legacy authorship claims by
    /// this signer and holds every other invalid value. The guard restores normal verification
    /// even if the pass returns an error or unwinds.
    pub fn with_legacy_repair_filter<R>(&self, operation: impl FnOnce() -> R) -> R {
        let previous = std::mem::replace(&mut self.write().repair_legacy_claims_only, true);
        struct Restore(DeviceSigner, bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                self.0.write().repair_legacy_claims_only = self.1;
            }
        }
        let _restore = Restore(self.clone(), previous);
        operation()
    }

    /// Trusts the device lists a host sent before the snapshot of a link (FR-016): every list is
    /// checked against `vault_pubkey`, and the signers of the effective one replace the current
    /// ones. Returns whether the signers changed.
    pub fn trust_lists(
        &self,
        vault_pubkey: &[u8; 32],
        lists: &[StoredList],
    ) -> Result<bool, NoValidList> {
        let trusted = signers::from_lists(lists, vault_pubkey).ok_or(NoValidList)?;
        Ok(self.replace(trusted, true))
    }

    /// Records that the bootstrap of this open created the device key of `installation`.
    pub fn set_created_key(&self, installation: Uuid) {
        self.write().created_for = Some(installation);
    }

    /// Whether the bootstrap of this open created the device key of `installation`; answers
    /// `true` once, so a second run of genesis in the same open sees the key as there before.
    pub fn take_created_key(&self, installation: Uuid) -> bool {
        let mut state = self.write();
        let created = state.created_for == Some(installation);
        if created {
            state.created_for = None;
        }
        created
    }

    /// Whether this open created the device key without consuming the marker. Genesis only
    /// consumes it after its database transaction commits.
    pub fn created_key_for(&self, installation: Uuid) -> bool {
        self.read().created_for == Some(installation)
    }

    /// The vault device uuid the bootstrap registered, `None` before the store opened.
    pub fn device_uuid(&self) -> Option<Uuid> {
        self.read().device
    }

    /// The signers this provider trusts now.
    pub fn signers(&self) -> Signers {
        self.read().signers.clone()
    }

    /// Makes this provider the one [`Self::of`] finds for the store of `device_uuid`.
    pub fn register(&self, device_uuid: Uuid) {
        let mut state = self.write();
        state.device = Some(device_uuid);
        if let Some(own) = state.own.as_ref().map(|own| own.pubkey) {
            state.signers = state.signers.clone().with_own(own, device_uuid);
        }
        drop(state);
        let mut registry = registry().lock().unwrap_or_else(|e| e.into_inner());
        registry.retain(|_, state| state.strong_count() > 0);
        registry.insert(device_uuid, Arc::downgrade(&self.state));
    }

    /// The provider of the open store `db`, if its bootstrap registered one.
    pub fn of(db: &Database) -> Option<Self> {
        let registry = registry().lock().unwrap_or_else(|e| e.into_inner());
        let state = registry.get(&db.device_id())?.upgrade()?;
        Some(Self { state })
    }

    fn replace(&self, signers: Signers, has_effective_list: bool) -> bool {
        let mut state = self.write();
        let own = state.own.as_ref().map(|own| own.pubkey);
        let next = match (own, state.device) {
            (Some(own), Some(device)) => signers.with_own(own, device),
            _ => signers,
        };
        // Adding a valid list that names only the already trusted own key changes which new
        // attestations may be created, but it does not change verification of held groups.
        let changed = next != state.signers;
        state.signers = next;
        state.has_effective_list = has_effective_list;
        state.held_retry_pending |= changed;
        changed
    }

    /// Takes the request to retry held groups: `true` when one was pending. A refresh that sets
    /// it again meanwhile is not lost, since the flag is clear again and the next call sees it.
    fn claim_held_retry(&self) -> bool {
        std::mem::take(&mut self.write().held_retry_pending)
    }

    /// Puts a claimed request back, as a retry that failed leaves its groups held.
    fn restore_held_retry(&self) {
        self.write().held_retry_pending = true;
    }

    fn read(&self) -> RwLockReadGuard<'_, State> {
        self.state.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self) -> RwLockWriteGuard<'_, State> {
        self.state.write().unwrap_or_else(|e| e.into_inner())
    }
}

impl SignatureProvider for DeviceSigner {
    fn sign_column(&self, preimage: &[u8]) -> haex_crdt::Result<Vec<u8>> {
        let state = self.read();
        let own = state.own.as_ref().ok_or_else(|| {
            haex_crdt::Error::consumer("sync: the device key is not loaded, nothing can be signed")
        })?;
        let device = state.device.ok_or_else(|| {
            haex_crdt::Error::consumer(
                "sync: the device identity is not loaded, nothing can be signed",
            )
        })?;
        let hlc = preimage_hlc(preimage).ok_or_else(|| {
            haex_crdt::Error::consumer("sync: the column to sign carries no timestamp")
        })?;
        let origin = crate::sync::progress::origin_of(hlc).ok_or_else(|| {
            haex_crdt::Error::consumer(
                "sync: the column HLC has no device origin, nothing can be signed",
            )
        })?;
        let foreign = origin != device;
        let authored = hlc != ADDED_COLUMN_BASELINE_HLC;
        let own_trust = state.signers.get(&own.pubkey);
        if matches!(own_trust, Some(Signer::Removed { limit_hlc }) if compare_hlc_strings(hlc, limit_hlc) == Ordering::Greater)
        {
            return Err(haex_crdt::Error::consumer(
                "sync: the removed device is past its signing limit",
            ));
        }
        if foreign && authored {
            match state.signers.for_device_uuid(origin) {
                Some(Signer::Removed { limit_hlc })
                    if compare_hlc_strings(hlc, limit_hlc) == Ordering::Greater =>
                {
                    return Err(haex_crdt::Error::consumer(
                        "sync: the column author is past its removal limit",
                    ));
                }
                Some(_) => {}
                // A legacy store may have values from another device but no valid device list
                // yet. Let the one-time signature upgrade finish; verification still holds this
                // attestation as UnknownSigner until a valid list names the original author.
                None if !state.has_effective_list => {}
                None => {
                    return Err(haex_crdt::Error::consumer(
                        "sync: the column author is not on the effective device list",
                    ));
                }
            }
        }
        let (format, domain) = if foreign {
            (FORMAT_V2, Domain::ColumnAttestation)
        } else {
            (FORMAT_V1, Domain::Column)
        };
        let signature =
            signing::sign(domain, preimage, &own.secret).map_err(haex_crdt::Error::consumer)?;
        let mut bytes = Vec::with_capacity(SIGNATURE_LEN);
        bytes.push(format);
        bytes.extend_from_slice(&own.pubkey);
        bytes.extend_from_slice(&signature);
        Ok(bytes)
    }

    fn verify_column(&self, preimage: &[u8], sig: &JsonValue) -> Verdict {
        let state = self.read();
        let invalid = || {
            if state.repair_legacy_claims_only {
                Verdict::UnknownSigner
            } else {
                Verdict::Invalid
            }
        };
        let Some((format, pubkey, signature)) = sig.as_str().and_then(parse_any_signature) else {
            return invalid();
        };
        let Some(signer) = state.signers.get(&pubkey) else {
            return Verdict::UnknownSigner;
        };
        let Some(device_uuid) = state.signers.device_uuid(&pubkey) else {
            return invalid();
        };
        let Some(hlc) = preimage_hlc(preimage) else {
            return invalid();
        };
        let Some(origin) = crate::sync::progress::origin_of(hlc) else {
            return invalid();
        };
        let own_pubkey = state.own.as_ref().map(|own| own.pubkey);
        if state.repair_legacy_claims_only
            && format == FORMAT_V1
            && own_pubkey == Some(pubkey)
            && origin != device_uuid
            && signing::verify(Domain::Column, preimage, &signature, &pubkey).is_ok()
        {
            return Verdict::Invalid;
        }
        let domain = if format == FORMAT_V2 {
            // A removed device never vouches: the timestamp is the author's and says nothing
            // about when the removed device signed. The author cannot vouch for itself.
            if !matches!(signer, Signer::Trusted) || origin == device_uuid {
                return invalid();
            }
            if hlc != ADDED_COLUMN_BASELINE_HLC {
                let Some(author) = state.signers.for_device_uuid(origin) else {
                    return Verdict::UnknownSigner;
                };
                if matches!(author, Signer::Removed { limit_hlc } if compare_hlc_strings(hlc, limit_hlc) == Ordering::Greater)
                {
                    return invalid();
                }
            }
            Domain::ColumnAttestation
        } else {
            if origin != device_uuid {
                return invalid();
            }
            match signer {
                Signer::Trusted => {}
                Signer::Removed { limit_hlc }
                    if compare_hlc_strings(hlc, limit_hlc) != Ordering::Greater => {}
                Signer::Removed { .. } => return invalid(),
            }
            Domain::Column
        };
        match signing::verify(domain, preimage, &signature, &pubkey) {
            Ok(()) => Verdict::Valid,
            Err(_) => invalid(),
        }
    }

    fn author_id(&self) -> AuthorId {
        self.read()
            .own
            .as_ref()
            .map(|own| AuthorId(keys::hex(&own.pubkey)))
            .unwrap_or_else(AuthorId::anonymous)
    }
}

/// Reloads the signers of `db` and, when they changed, retries the groups the crate holds, so a
/// change of a device that a new list names applies (FR-014). Returns the tables the released
/// groups changed, for the follow-up work after a sync.
pub fn refresh(db: &Database) -> haex_crdt::Result<BTreeSet<String>> {
    let Some(signer) = DeviceSigner::of(db) else {
        return Ok(BTreeSet::new());
    };
    query::read(db, |r| signer.reload(r))?;
    retry_pending(db)
}

/// Retries held groups after a trust change, and returns the tables they changed. The request is
/// claimed before the retry, so one that arrives meanwhile stays; a retry that errors puts it
/// back, and a later refresh makes another attempt even though the signer map is current.
pub fn retry_pending(db: &Database) -> haex_crdt::Result<BTreeSet<String>> {
    let Some(signer) = DeviceSigner::of(db) else {
        return Ok(BTreeSet::new());
    };
    if !signer.claim_held_retry() {
        return Ok(BTreeSet::new());
    }
    match crate::sync::inbound::retry::try_retry(db) {
        Ok(released) => Ok(released.tables),
        Err(error) => {
            signer.restore_held_retry();
            Err(error)
        }
    }
}

/// Runs `write` in one transaction of `db` and, once it has committed, reloads the signers: a
/// device list this device stores, such as the one that admits a new device, is trusted at once,
/// and the changes held for its devices apply (FR-014). Every local writer of `device_lists` goes
/// through here. The reload follows the commit, so a write that rolls back trusts nothing new; a
/// reload that fails is logged and repeated by the next one, since the write itself stands.
pub fn write_and_reload<T>(
    db: &Database,
    write: impl FnOnce(&mut CrdtTransaction<'_>) -> haex_crdt::Result<T>,
) -> haex_crdt::Result<T> {
    let written = db.write(write)?;
    if let Err(error) = refresh(db) {
        log::warn!("sync: reloading the signers after a device list write failed: {error}");
    }
    Ok(written)
}

/// The public key and the signature of a column signature of the format `0x01` in hex
/// (contracts/column-signature.md).
pub fn parse_signature(hex: &str) -> Option<([u8; 32], [u8; 64])> {
    match parse_any_signature(hex)? {
        (FORMAT_V1, pubkey, signature) => Some((pubkey, signature)),
        _ => None,
    }
}

/// The format byte, the public key and the signature of a column signature of either format.
fn parse_any_signature(hex: &str) -> Option<(u8, [u8; 32], [u8; 64])> {
    let bytes = decode_hex(hex)?;
    let bytes: [u8; SIGNATURE_LEN] = bytes.try_into().ok()?;
    if bytes[0] != FORMAT_V1 && bytes[0] != FORMAT_V2 {
        return None;
    }
    let pubkey: [u8; 32] = bytes[1..33].try_into().ok()?;
    let signature: [u8; 64] = bytes[33..].try_into().ok()?;
    Some((bytes[0], pubkey, signature))
}

/// The HLC of a column preimage: its fourth length-prefixed field, after table, row key and
/// column.
pub fn preimage_hlc(preimage: &[u8]) -> Option<&str> {
    let mut rest = preimage;
    for _ in 0..3 {
        rest = skip_field(rest)?;
    }
    let (len, rest) = split_len(rest)?;
    std::str::from_utf8(rest.get(..len)?).ok()
}

fn split_len(bytes: &[u8]) -> Option<(usize, &[u8])> {
    let (len, rest) = bytes.split_first_chunk::<4>()?;
    Some((usize::try_from(u32::from_be_bytes(*len)).ok()?, rest))
}

fn skip_field(bytes: &[u8]) -> Option<&[u8]> {
    let (len, rest) = split_len(bytes)?;
    rest.get(len..)
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
#[path = "column_signer_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "column_signer_attest_tests.rs"]
mod attest_tests;

#[cfg(test)]
#[path = "column_signer_baseline_tests.rs"]
mod baseline_tests;
