//! Tests of the declaration and the reference mark (spec 111 T011): what is stored, where, and
//! that a copy of the vault file keeps it.

// The tests read and checkpoint on the raw connection and open a copy of the vault file.
#![allow(clippy::disallowed_methods)]

use std::sync::Arc;

use haex_crdt::{Database, DatabaseConfig, SqlCipherKey, TestSigner};

use super::declaration::{declare, read_state, set_reference, undeclare};
use super::store::{insert_result, insert_run, list_runs, NewRun, ResultRow};
use crate::identity::{
    haex_migration_source, installation_id_path, HaexBootstrap, HAEX_TRIGGER_VERSION,
};
use crate::passwords::test_support::open_test_vault;
use crate::storage::query::Query;
use crate::vault_gate::{VaultDb, VaultGate};

fn vault() -> (tempfile::TempDir, VaultDb) {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    (dir, vault)
}

fn state(vault: &VaultDb) -> super::declaration::State {
    vault.read_blocking(|q| read_state(q)).expect("state")
}

#[test]
fn a_new_vault_is_not_declared_and_not_a_reference_device() {
    let (_dir, vault) = vault();
    let state = state(&vault);
    assert!(!state.declared);
    assert_eq!(state.declared_at_ms, None);
    assert!(!state.reference_device);
    assert_eq!(state.active_run, None);
}

#[test]
fn declaring_stores_the_time_once_and_undeclaring_clears_it() {
    let (_dir, vault) = vault();
    vault
        .write_blocking(|tx| declare(tx, false, 1_000))
        .expect("declare");
    vault
        .write_blocking(|tx| declare(tx, false, 2_000))
        .expect("declare again");
    let declared = state(&vault);
    assert!(declared.declared);
    assert_eq!(declared.declared_at_ms, Some(1_000), "the first time stays");

    vault
        .write_blocking(|tx| undeclare(tx, false))
        .expect("undeclare");
    let ended = state(&vault);
    assert!(!ended.declared);
    assert_eq!(ended.declared_at_ms, None);
}

#[test]
fn the_published_vault_neither_declares_nor_ends_a_declaration() {
    let (_dir, vault) = vault();
    assert!(vault.write_blocking(|tx| declare(tx, true, 1)).is_err());
    assert!(vault.write_blocking(|tx| undeclare(tx, true)).is_err());
    assert!(!state(&vault).declared);
}

#[test]
fn the_reference_mark_is_independent_of_the_declaration() {
    let (_dir, vault) = vault();
    vault
        .write_blocking(|tx| set_reference(tx, true))
        .expect("mark");
    assert!(state(&vault).reference_device);
    assert!(!state(&vault).declared);

    vault
        .write_blocking(|tx| declare(tx, false, 1))
        .expect("declare");
    vault
        .write_blocking(|tx| undeclare(tx, false))
        .expect("undeclare");
    assert!(state(&vault).reference_device, "ending it keeps the mark");

    vault
        .write_blocking(|tx| set_reference(tx, false))
        .expect("unmark");
    assert!(!state(&vault).reference_device);
}

#[test]
fn nothing_of_it_reaches_the_sync() {
    let (_dir, vault) = vault();
    let dirty = |vault: &VaultDb| -> i64 {
        vault
            .read_blocking(|q| {
                Ok(q.query_row(
                    "SELECT COUNT(*) FROM haex_crdt_dirty_tables_no_sync",
                    &[],
                    |r| r.get(0),
                )?
                .unwrap_or(0))
            })
            .expect("dirty tables")
    };
    let before = dirty(&vault);

    vault
        .write_blocking(|tx| {
            declare(tx, false, 1)?;
            set_reference(tx, true)
        })
        .expect("write");

    assert_eq!(dirty(&vault), before, "no table was marked for the sync");
}

fn open_copy(dir: &std::path::Path) -> Database {
    Database::open(DatabaseConfig {
        path: dir.join("vault.db"),
        key: SqlCipherKey::new("passwords-unit-test"),
        create_if_missing: false,
        bootstrap: Arc::new(HaexBootstrap::new(installation_id_path(dir))),
        signature_provider: Arc::new(TestSigner::new(&uuid::Uuid::new_v4().to_string())),
        migration_source: haex_migration_source(),
        trigger_version: HAEX_TRIGGER_VERSION,
        max_transaction_bytes: haex_crdt::MAX_CRDT_TRANSACTION_BYTES,
        max_value_bytes: haex_crdt::MAX_VALUE_BYTES,
        hold_limits: haex_crdt::HoldLimits::default(),
        hold_policy: Arc::new(haex_crdt::NoHoldPolicy),
    })
    .expect("open the copy")
}

#[test]
fn a_copy_of_the_vault_file_keeps_the_declaration_and_the_results() {
    let _turn = super::test_support::turn();
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    vault
        .write_blocking(|tx| {
            declare(tx, false, 7)?;
            set_reference(tx, true)?;
            insert_run(
                tx,
                &NewRun {
                    run_id: "r1".to_owned(),
                    started_at_ms: 1,
                    vault_kind: "custom".to_owned(),
                },
            )?;
            insert_result(
                tx,
                "r1",
                &ResultRow {
                    seq: 1,
                    suite: "platform".to_owned(),
                    check_id: "platform.a".to_owned(),
                    name: "A".to_owned(),
                    outcome: "passed".to_owned(),
                    duration_ms: 1,
                    detail: None,
                    tried: None,
                    value: None,
                    unit: None,
                    target: None,
                    judged: false,
                    source: "app".to_owned(),
                },
            )
        })
        .expect("write");
    // The copy must hold every row: fold the write-ahead log into the file.
    vault
        .read_blocking(|_| Ok(()))
        .expect("the vault stays readable");
    drop(vault);

    let first = dir.path().to_path_buf();
    let second = tempfile::tempdir().expect("second device");
    // Reopen to checkpoint, then copy the file.
    let reopened = open_copy(&first);
    reopened
        .with_connection(|conn| {
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            Ok(())
        })
        .expect("checkpoint");
    drop(reopened);
    std::fs::copy(first.join("vault.db"), second.path().join("vault.db")).expect("copy");

    let copy = VaultGate::new()
        .vault_db(Arc::new(open_copy(second.path())))
        .unwrap();
    let state = state(&copy);
    assert!(state.declared && state.reference_device);
    assert_eq!(state.declared_at_ms, Some(7));
    let runs = copy.read_blocking(|q| list_runs(q)).expect("runs");
    assert_eq!(runs.len(), 1);
}
