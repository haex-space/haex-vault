//! Whether this vault is the published test vault (spec 111 FR-005, research R2).
//!
//! Two facts must both hold: the fingerprint of the vault identity equals [`IDENTITY`], and the
//! content fingerprint equals [`CONTENT`]. Identity alone is forgeable (copy the vault, edit a
//! row); the content fingerprint catches the edit. A stored "this is a test vault" setting is
//! not used: whoever can write the vault could set it.
//!
//! The content fingerprint is a SHA-256 over a canonical dump of the synced tables: table names
//! sorted, each table's rows sorted, every value length-prefixed. It leaves out the columns
//! haex-crdt keeps for itself (they end in `_no_sync`), the tables of [`PER_DEVICE`], and every
//! `_no_sync` table, so a run of the self-test does not change it (FR-018). It is not a hash of
//! the file, which differs at every build (salts, page order).

use haex_crdt::rusqlite::types::ValueRef;
use sha2::{Digest, Sha256};

use crate::instances::vault_id::fingerprint_of;
use crate::storage::query::Query;
use crate::sync::keys;
use crate::sync::replica::synced_tables;

/// The vault identity of the published vault: the fingerprint of the public key derived from
/// [`super::vault_builder::seed`].
pub const IDENTITY: &str = "cc8a932a148a9a33ab26a3ea2e7581247b3c25f085dea54f3d9b4e68d07bbd65";

/// The content fingerprint of the published vault, as `build_test_vault` prints it. CI builds the
/// vault and fails when this constant differs from what the build produces.
pub const CONTENT: &str = "0a049b8fe0a1aa61447669dccfb1f713a30b0e61a325f415329087c8be52e7d3";

/// Synced tables that hold what is per device or per build, not the content of the vault: the
/// device list, the content keys and their envelopes the sync genesis mints, the devices this
/// installation knows, the own card with its device keys, the preset marketplace with the time it
/// was added, and the preferences (a device that opens the vault as a copy leaves its notice there;
/// the built vault holds none), and the state of an extension on each device, which a device writes
/// when it first starts the test extension. Two builds of the same seed differ in exactly these, and
/// a device that opens the vault adds its own rows to them.
pub const PER_DEVICE: &[&str] = &[
    "device_lists",
    "extension_device_status",
    "haex_contacts_own_card",
    "haex_marketplaces",
    "known_devices",
    "preferences",
    "vault_key_envelopes",
    "vault_key_generations",
];

/// What the published vault is, as two fingerprints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expected<'a> {
    pub identity: &'a str,
    pub content: &'a str,
}

/// The constants of this build.
pub const PUBLISHED: Expected<'static> = Expected {
    identity: IDENTITY,
    content: CONTENT,
};

/// `true` when the open vault is the published test vault.
pub fn is_published(q: &mut impl Query) -> haex_crdt::Result<bool> {
    matches(q, PUBLISHED)
}

/// Decides, once per session and before any service starts, whether this vault is the published
/// one, and tells the state (spec 111 T015). Until classification succeeds, the state stays
/// restricted so no mutation can race the check or turn a read error into an unrestricted session.
pub async fn apply_at_unlock(state: &crate::state::AppState) {
    let published = match state.database() {
        Ok(db) => match db.read(|q| is_published(q)).await {
            Ok(published) => published,
            Err(error) => {
                log::warn!("selftest: the published test vault could not be checked: {error}");
                return;
            }
        },
        Err(error) => {
            log::warn!("selftest: the published test vault could not be checked: {error}");
            return;
        }
    };
    state.set_published_test_vault(published);
}

/// [`is_published`] against other fingerprints; the tests build vaults of their own.
pub fn matches(q: &mut impl Query, expected: Expected<'_>) -> haex_crdt::Result<bool> {
    let Some(pubkey) = keys::vault_pubkey(q)? else {
        return Ok(false);
    };
    if fingerprint_of(&pubkey) != expected.identity {
        return Ok(false);
    }
    Ok(content_fingerprint(q)? == expected.content)
}

/// The content fingerprint of the open vault, as lower-case hex.
pub fn content_fingerprint(q: &mut impl Query) -> haex_crdt::Result<String> {
    let mut hasher = Sha256::new();
    for table in synced_tables(q)? {
        if PER_DEVICE.contains(&table.as_str()) {
            continue;
        }
        let rows = encoded_rows(q, &table)?;
        // A table without rows adds nothing, so a migration that only adds an empty table does
        // not change the fingerprint.
        if rows.is_empty() {
            continue;
        }
        put(&mut hasher, table.as_bytes());
        hasher.update((rows.len() as u64).to_le_bytes());
        for row in &rows {
            put(&mut hasher, row);
        }
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// The rows of `table` as bytes, sorted; the order of the database does not matter.
pub(super) fn encoded_rows(q: &mut impl Query, table: &str) -> haex_crdt::Result<Vec<Vec<u8>>> {
    let mut rows = q.query_map(&format!("SELECT * FROM \"{table}\""), &[], |row| {
        Ok(encode_row(row))
    })?;
    rows.sort();
    Ok(rows)
}

/// One row as bytes: the name and the typed value of each column that is not haex-crdt's.
fn encode_row(row: &haex_crdt::rusqlite::Row<'_>) -> Vec<u8> {
    let statement = row.as_ref();
    let mut bytes = Vec::new();
    for (index, name) in statement.column_names().into_iter().enumerate() {
        if name.ends_with("_no_sync") {
            continue;
        }
        push(&mut bytes, name.as_bytes());
        match row.get_ref(index).unwrap_or(ValueRef::Null) {
            ValueRef::Null => bytes.push(0),
            ValueRef::Integer(value) => {
                bytes.push(1);
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            ValueRef::Real(value) => {
                bytes.push(2);
                bytes.extend_from_slice(&value.to_bits().to_le_bytes());
            }
            ValueRef::Text(value) => {
                bytes.push(3);
                push(&mut bytes, value);
            }
            ValueRef::Blob(value) => {
                bytes.push(4);
                push(&mut bytes, value);
            }
        }
    }
    bytes
}

fn push(bytes: &mut Vec<u8>, value: &[u8]) {
    bytes.extend_from_slice(&(value.len() as u64).to_le_bytes());
    bytes.extend_from_slice(value);
}

fn put(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value);
}

#[cfg(test)]
#[path = "published_tests.rs"]
mod tests;
