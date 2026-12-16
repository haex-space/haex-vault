//! Tests of the builder (spec 111 T016): the same seed gives the same fingerprints, the vault
//! holds its documented entries, and another installation can open it and still sees the
//! published vault.

#![allow(clippy::disallowed_methods)]

use std::path::Path;

use haex_crdt::Database;

use super::{build, build_open, fresh_passphrase, FILE_NAME, KNOWN_CONTACTS};
use crate::identity::installation_id_path;
use crate::instances::vault_config::vault_config;
use crate::selftest::published::{matches, Expected, CONTENT, IDENTITY};
use crate::storage::query::{self, Query};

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
    let built = build(built_in.path(), "pw").unwrap();

    let elsewhere = tempfile::tempdir().unwrap();
    let copy = elsewhere.path().join(FILE_NAME);
    std::fs::copy(&built.path, &copy).unwrap();
    let id_file = installation_id_path(elsewhere.path());
    let db = open_as_app_does(&copy, &id_file);

    let expected = Expected {
        identity: &built.identity,
        content: &built.content,
    };
    assert!(query::read(&db, |q| matches(q, expected)).unwrap());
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
