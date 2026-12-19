//! Tests of the recognition of the published test vault (spec 111 T012, T013, research R2): the
//! content fingerprint, and the verdict that needs the identity and the content together.

#![allow(clippy::disallowed_methods)]

use super::{content_fingerprint, is_published, matches, Expected};
use crate::selftest::declaration;
use crate::selftest::eligibility::{check_with, Eligibility, Refusal};
use crate::selftest::vault_builder::{build_open, Built};
use crate::storage::query;

fn expected(built: &Built) -> Expected<'_> {
    Expected {
        identity: &built.identity,
        content: &built.content,
    }
}

fn fingerprint(db: &haex_crdt::Database) -> String {
    query::read(db, |q| content_fingerprint(q)).unwrap()
}

#[test]
fn the_fingerprint_changes_when_one_synced_row_is_edited() {
    let dir = tempfile::tempdir().unwrap();
    let (db, built) = build_open(dir.path(), "pw").unwrap();
    assert_eq!(fingerprint(&db), built.content);

    db.write(|tx| {
        tx.execute(
            "UPDATE haex_contacts SET display_name = 'Edited' WHERE id = 'selftest-contact-1'",
            &[],
        )?;
        Ok(())
    })
    .unwrap();
    assert_ne!(fingerprint(&db), built.content);
}

#[test]
fn a_write_to_a_table_that_does_not_sync_leaves_the_fingerprint_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (db, built) = build_open(dir.path(), "pw").unwrap();
    db.write(|tx| declaration::declare(tx, false, 5)).unwrap();
    db.write(|tx| declaration::set_reference(tx, true)).unwrap();
    assert_eq!(fingerprint(&db), built.content);
}

#[test]
fn identity_and_content_together_make_the_published_vault() {
    let dir = tempfile::tempdir().unwrap();
    let (db, built) = build_open(dir.path(), "pw").unwrap();
    assert!(query::read(&db, |q| matches(q, expected(&built))).unwrap());

    let other_identity = Expected {
        identity: "00",
        content: &built.content,
    };
    assert!(!query::read(&db, |q| matches(q, other_identity)).unwrap());
    let other_content = Expected {
        identity: &built.identity,
        content: "00",
    };
    assert!(!query::read(&db, |q| matches(q, other_content)).unwrap());
}

#[test]
fn a_vault_with_the_identity_but_edited_content_is_judged_as_any_vault() {
    let dir = tempfile::tempdir().unwrap();
    let (db, built) = build_open(dir.path(), "pw").unwrap();
    db.write(|tx| {
        tx.execute(
            "UPDATE haex_contacts SET note = 'forged' WHERE id = 'selftest-contact-2'",
            &[],
        )?;
        Ok(())
    })
    .unwrap();

    let gate = |db: &haex_crdt::Database| {
        query::read(db, |q| check_with(q, true, expected(&built))).unwrap()
    };
    assert_eq!(gate(&db), Eligibility::Refused(Refusal::NotATestVault));
    db.write(|tx| declaration::declare(tx, false, 5)).unwrap();
    assert_eq!(gate(&db), Eligibility::Declared);
}

#[test]
fn the_unedited_published_vault_is_eligible_without_a_declaration() {
    let dir = tempfile::tempdir().unwrap();
    let (db, built) = build_open(dir.path(), "pw").unwrap();
    let verdict = query::read(&db, |q| check_with(q, true, expected(&built))).unwrap();
    assert_eq!(verdict, Eligibility::Published);
    // With developer mode off nothing is read, the published vault included.
    let off = query::read(&db, |q| check_with(q, false, expected(&built))).unwrap();
    assert_eq!(off, Eligibility::Refused(Refusal::DeveloperModeOff));
}

#[test]
fn an_ordinary_vault_is_not_the_published_one() {
    let (_dir, db) = crate::passwords::test_support::open_test_vault();
    assert!(!query::read(&db, |q| is_published(q)).unwrap());
}
