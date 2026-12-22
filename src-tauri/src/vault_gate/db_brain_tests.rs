//! Tests for the vault's database as haex-brain's `Transactions`.

use std::sync::Arc;

use brain_core::actor::Actor;
use brain_kb::pages::add_page;
use brain_kb::KbError;
use brain_store::db::{Query, Transactions};
use brain_store::wiki_repo::PageKind;
use futures::FutureExt;
use haex_crdt::Database;

use crate::identity::installation_id_path;
use crate::instances::vault_config::vault_config;
use crate::vault_gate::{VaultDb, VaultGate};

fn open_throwaway() -> (tempfile::TempDir, Arc<Database>) {
    let tmp = tempfile::tempdir().expect("temp dir");
    let db = Database::open(vault_config(
        "vault-db-brain-test-passphrase",
        &tmp.path().join("vault.db"),
        &installation_id_path(tmp.path()),
        true,
    ))
    .expect("open a throwaway database");
    (tmp, Arc::new(db))
}

fn add(vault_db: &VaultDb, title: &str) -> Result<(), KbError> {
    Transactions::write(vault_db, |tx| {
        add_page(tx, &Actor::User, "Physik", title, PageKind::Concept).map(drop)
    })
}

/// The row HLC of every page, by title.
fn page_hlcs(vault_db: &VaultDb) -> Vec<(String, Option<String>)> {
    Transactions::read(vault_db, |r| {
        r.query_map(
            "SELECT title, haex_hlc_no_sync FROM page ORDER BY title",
            &[],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(KbError::from)
    })
    .expect("read pages")
}

#[test]
fn a_brain_write_is_stamped_by_the_crdt_transformer() {
    let (_tmp, db) = open_throwaway();
    let vault_db = VaultGate::new().vault_db(db).expect("open gate");

    add(&vault_db, "Pendel").expect("write a page");

    let pages = page_hlcs(&vault_db);
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].0, "Pendel");
    assert!(
        pages[0].1.is_some(),
        "the page row carries the transaction HLC"
    );
}

#[test]
fn a_caller_error_comes_back_as_itself_and_nothing_is_written() {
    let (_tmp, db) = open_throwaway();
    let vault_db = VaultGate::new().vault_db(db).expect("open gate");

    let error = Transactions::write(&vault_db, |tx| {
        add_page(tx, &Actor::User, "Physik", "Pendel", PageKind::Concept)?;
        Err::<(), _>(KbError::Invalid("stop".into()))
    })
    .expect_err("the closure failed");

    assert!(
        matches!(&error, KbError::Invalid(reason) if reason == "stop"),
        "{error:?}"
    );
    assert!(page_hlcs(&vault_db).is_empty(), "the write rolled back");
}

#[test]
fn a_commit_wakes_the_sync_service_and_a_rollback_does_not() {
    let (_tmp, db) = open_throwaway();
    let gate = VaultGate::new();
    let notify = gate.sync_notify();
    let vault_db = gate.vault_db(db).expect("open gate");

    let _ = Transactions::write(&vault_db, |_| {
        Err::<(), _>(KbError::Invalid("rollback".into()))
    });
    assert!(
        notify.notified().now_or_never().is_none(),
        "a rolled back write wakes nobody"
    );

    add(&vault_db, "Pendel").expect("write a page");
    assert!(
        notify.notified().now_or_never().is_some(),
        "the commit left a wake-up"
    );
}
