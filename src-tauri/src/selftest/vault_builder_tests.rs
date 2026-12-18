//! Tests of the builder (spec 111 T016): the same seed gives the same fingerprints, the vault
//! holds its documented entries, and another installation can open it and still sees the
//! published vault.

#![allow(clippy::disallowed_methods)]

use std::path::Path;

use haex_crdt::Database;

use super::{build, build_open, fresh_passphrase, FILE_NAME, KNOWN_CONTACTS};
use crate::identity::installation_id_path;
use crate::instances::vault_config::vault_config;
use crate::selftest::published::{content_fingerprint, CONTENT, IDENTITY, PER_DEVICE};
use crate::storage::query::{self, Query};
use crate::sync::replica::synced_tables;

#[test]
fn two_builds_from_the_same_seed_have_the_same_fingerprints() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let a = build(first.path(), &fresh_passphrase()).unwrap();
    let b = build(second.path(), &fresh_passphrase()).unwrap();
    assert_eq!(a.identity, b.identity);
    assert_eq!(a.content, b.content);
}

#[test]
fn the_vault_holds_exactly_its_documented_contacts() {
    let dir = tempfile::tempdir().unwrap();
    let (db, _) = build_open(dir.path(), "pw").unwrap();
    let mut names: Vec<(String, String)> = query::read(&db, |q| {
        q.query_map(
            "SELECT id, display_name FROM haex_contacts \
             WHERE id LIKE 'selftest-contact-%' ORDER BY id",
            &[],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    })
    .unwrap();
    let documented: Vec<(String, String)> = KNOWN_CONTACTS
        .iter()
        .map(|(id, name)| (id.to_string(), name.to_string()))
        .collect();
    assert_eq!(names, documented);
    names.clear();
}

#[test]
fn the_passphrase_of_a_build_is_new_each_time_and_long_enough() {
    let (a, b) = (fresh_passphrase(), fresh_passphrase());
    assert_ne!(a, b);
    assert!(a.len() >= 32);
}

#[test]
fn a_build_leaves_the_vault_and_nothing_of_the_machine_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    build(dir.path(), "pw").unwrap();
    assert!(dir.path().join(FILE_NAME).exists());
    assert!(!installation_id_path(dir.path()).exists());
}

/// A device that is not the builder opens the vault: the sync genesis enrols it as a copy and adds
/// its own device rows, which the fingerprint does not count.
#[test]
fn another_installation_opens_the_vault_and_it_is_still_the_published_one() {
    let built_in = tempfile::tempdir().unwrap();
    let (built_db, built) = build_open(built_in.path(), "pw").unwrap();
    let before = content_tables(&built_db);
    drop(built_db);

    let elsewhere = tempfile::tempdir().unwrap();
    let copy = elsewhere.path().join(FILE_NAME);
    std::fs::copy(&built.path, &copy).unwrap();
    let id_file = installation_id_path(elsewhere.path());
    let db = open_as_app_does(&copy, &id_file);

    let identity = crate::storage::query::read(&db, |q| {
        crate::sync::keys::vault_pubkey(q)
            .map(|key| key.map(|pubkey| crate::instances::vault_id::fingerprint_of(&pubkey)))
    })
    .unwrap();
    assert_eq!(identity.as_deref(), Some(built.identity.as_str()));
    let content = query::read(&db, |q| content_fingerprint(q)).unwrap();
    let after = content_tables(&db);
    let changed: Vec<_> = before
        .keys()
        .chain(after.keys())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter(|table| before.get(*table) != after.get(*table))
        .cloned()
        .collect();
    assert!(changed.is_empty(), "content rows changed in: {changed:?}");
    assert_eq!(
        content, built.content,
        "the content fingerprint stays stable; content rows changed in: {changed:?}"
    );
}

fn content_tables(db: &Database) -> std::collections::BTreeMap<String, Vec<Vec<u8>>> {
    query::read(db, |q| {
        let mut tables = std::collections::BTreeMap::new();
        for table in synced_tables(q)? {
            if PER_DEVICE.contains(&table.as_str()) {
                continue;
            }
            let rows = crate::selftest::published::encoded_rows(q, &table)?;
            if !rows.is_empty() {
                tables.insert(table, rows);
            }
        }
        Ok(tables)
    })
    .unwrap()
}

fn open_as_app_does(path: &Path, id_file: &Path) -> Database {
    let db = Database::open(vault_config("pw", path, id_file, false)).unwrap();
    crate::storage::maintenance::run_after_open(&db);
    crate::sync::legacy_park_import::run_after_open(&db);
    crate::sync::genesis::run_after_open(&db, id_file, false);
    crate::marketplace::seed::ensure_preset(&db);
    db
}

/// The constants in the app are what a build produces. When this fails after a migration or a
/// change of the builder, take the new values from the message and put them into `published.rs`;
/// CI makes the same comparison on the built artifact.
#[test]
fn the_constants_of_the_app_are_what_a_build_produces() {
    let dir = tempfile::tempdir().unwrap();
    let built = build(dir.path(), "pw").unwrap();
    assert_eq!(built.identity, IDENTITY, "identity constant");
    assert_eq!(built.content, CONTENT, "content constant");
}
