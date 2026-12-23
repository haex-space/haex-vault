//! Signs again the values another device wrote that this device signed as its own (spec 118 US4,
//! FR-022, research R12).
//!
//! Before the attestation (format `0x02`), the upgrade pass signed every stored value with a claim
//! of authorship, whoever wrote it. Every other device answers `Invalid` to such a claim and refuses
//! the change group, so a link or a sync loses those values. The repair filter proves the stored
//! signature is an intact `0x01` signature by this device over a value whose HLC names another
//! device. Only those verified legacy claims are rejected for `Database::resign_rejected_once` to
//! replace; malformed signatures remain untouched.
//!
//! A value of a removed device counts up to that device's limit, also as an attestation (the
//! verifier checks it), so the repair vouches for nothing the vault would not accept from its
//! author.

use haex_crdt::Database;

use crate::locks::LockPoisoned;
use crate::storage::query::{self, Query};
use crate::sync::column_signer::DeviceSigner;
use crate::sync::{device_list, keys};

/// The record of this repair in the crate; a new key repeats the pass.
pub const KEY: &str = "attested-columns-1";

/// What a run did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// This many values got a new signature (0 once the repair is recorded).
    Resigned(usize),
    /// The vault has no signature provider (a test store without one).
    NoProvider,
    /// The vault has no valid device list yet; the next open tries again.
    NoDeviceList,
    /// The local device was removed and must not vouch for other devices' values.
    RemovedLocalSigner,
}

/// Runs the repair on an open vault, once the signers are loaded.
pub fn run(db: &Database) -> haex_crdt::Result<Outcome> {
    let Some(signer) = DeviceSigner::of(db).map_err(sync_error)? else {
        return Ok(Outcome::NoProvider);
    };
    query::read(db, |r| signer.reload(r))?;
    // Without a valid list the provider trusts the own key alone, which says nothing about removals.
    if !query::read(db, |r| has_effective_list(r))? {
        return Ok(Outcome::NoDeviceList);
    }
    if !signer.own_is_trusted().map_err(sync_error)? {
        return Ok(Outcome::RemovedLocalSigner);
    }
    signer
        .with_legacy_repair_filter(|| db.resign_rejected_once(KEY))
        .map_err(sync_error)?
        .map(Outcome::Resigned)
}

fn sync_error(error: LockPoisoned) -> haex_crdt::Error {
    haex_crdt::Error::consumer(error.to_string())
}

fn has_effective_list(q: &mut impl Query) -> haex_crdt::Result<bool> {
    let Some(vault) = keys::vault_pubkey(q)? else {
        return Ok(false);
    };
    let valid = device_list::valid_lists(&device_list::load_all(q)?, &vault);
    Ok(device_list::effective(&valid).is_some())
}

/// Runs [`run`] after a vault opened; logs the outcome and carries on on a failure, since the next
/// open tries again.
pub fn run_after_open(db: &Database) {
    match run(db) {
        Ok(Outcome::Resigned(0))
        | Ok(Outcome::NoProvider)
        | Ok(Outcome::NoDeviceList)
        | Ok(Outcome::RemovedLocalSigner) => {}
        Ok(Outcome::Resigned(count)) => log::info!(
            "sync: signed {count} values of other devices as attestations, so every device accepts them"
        ),
        Err(error) => log::warn!("sync: signing the values of other devices again failed: {error}"),
    }
}

#[cfg(test)]
#[path = "attested_repair_tests.rs"]
mod tests;
