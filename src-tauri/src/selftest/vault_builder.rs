//! Builds the published test vault (spec 111 T016, research R3): the same content from the same
//! public seed on every build, and a passphrase that exists only for that build.
//!
//! The vault identity comes from [`SEED`], so its fingerprint is the constant of
//! [`super::published`]. Device keys, the first device list and the content key are minted at
//! random by the sync genesis; they are per device and per build, and the content fingerprint
//! leaves them out. Neither the file nor the passphrase is committed (ADR 0031).

use std::path::{Path, PathBuf};

use haex_crdt::Database;
use sha2::{Digest, Sha256};

use crate::contacts::model::{Head, Origin, OriginKind};
use crate::contacts::store as contacts;
use crate::identity::installation_id_path;
use crate::instances::vault_config::vault_config;
use crate::sync::{genesis, keys};

/// The public seed of the published vault's identity. It protects nothing: the vault holds no
/// secret and is recognised by its content, not by this seed staying hidden.
pub fn seed() -> [u8; 32] {
    Sha256::digest(b"haex-vault published self-test vault, identity seed, v1").into()
}

/// The file name of the built vault.
pub const FILE_NAME: &str = "haex-selftest.db";

/// The entries the published vault holds besides its identity, documented so that anybody can see
/// what is in it: two contacts, each with a fixed id and name. Nothing in them is personal.
pub const KNOWN_CONTACTS: [(&str, &str); 2] = [
    ("selftest-contact-1", "Test Contact One"),
    ("selftest-contact-2", "Test Contact Two"),
];

/// The time written into the known entries, so two builds agree.
const FIXED_TIME: &str = "2026-01-01T00:00:00.000Z";
/// The seeded local provider is an application default, but its normal creation time is volatile.
const FIXED_PROVIDER_TIME: i64 = 0;

/// What a build produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub path: PathBuf,
    /// The fingerprint of the vault identity (the value the sidecar file of the vault holds).
    pub identity: String,
    /// The content fingerprint of [`super::published`].
    pub content: String,
}

/// Builds the vault into `dir`, locked with `passphrase`, and closes it.
pub fn build(dir: &Path, passphrase: &str) -> haex_crdt::Result<Built> {
    let built = build_open(dir, passphrase).map(|(_, built)| built)?;
    // The installation id names the machine that built the vault, not the vault; it does not ship.
    let _ = std::fs::remove_file(installation_id_path(dir));
    Ok(built)
}

/// A passphrase for one build: 24 random bytes as hex. It exists only with the artifact of that
/// build and is never committed or logged (ADR 0031).
pub fn fresh_passphrase() -> String {
    keys::hex(keys::random_bytes::<24>().as_slice())
}

/// [`build`], but the vault stays open: the tests read it and change it.
pub fn build_open(dir: &Path, passphrase: &str) -> haex_crdt::Result<(Database, Built)> {
    let path = dir.join(FILE_NAME);
    let installation_id_file = installation_id_path(dir);
    let db = Database::open(vault_config(passphrase, &path, &installation_id_file, true))?;
    // A published vault must have the same stable application defaults that a fresh app open adds;
    // otherwise its content fingerprint changes the first time another installation opens it.
    crate::storage::maintenance::run_after_open(&db);
    db.write(|tx| {
        tx.execute(
            "UPDATE providers SET created_at = ?1 WHERE id = ?2",
            haex_crdt::rusqlite::params![
                FIXED_PROVIDER_TIME,
                crate::providers::local::local_provider_id().to_string()
            ],
        )?;
        Ok(())
    })?;
    let seed = seed();
    db.write(|tx| keys::store_vault_secret(tx, &seed))?;
    genesis::run_after_open(&db, &installation_id_file, false);
    crate::marketplace::seed::ensure_preset(&db);
    db.write(|tx| {
        for (id, name) in KNOWN_CONTACTS {
            let head = Head {
                display_name: Some(name.to_owned()),
                ..Head::default()
            };
            let origin = Origin {
                kind: OriginKind::Haex,
                device: "published-test-vault".to_owned(),
                caller: "internal:selftest".to_owned(),
                account: None,
            };
            contacts::insert(tx, id, &head, &origin, FIXED_TIME)?;
        }
        Ok(())
    })?;
    let identity = crate::instances::vault_id::fingerprint(&db)
        .ok_or_else(|| haex_crdt::Error::consumer("the built vault has no identity"))?;
    let content = crate::storage::query::read(&db, |q| super::published::content_fingerprint(q))?;
    Ok((
        db,
        Built {
            path,
            identity,
            content,
        },
    ))
}

#[cfg(test)]
#[path = "vault_builder_tests.rs"]
mod tests;
