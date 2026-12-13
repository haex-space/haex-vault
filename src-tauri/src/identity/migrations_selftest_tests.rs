//! Migration tests for `0076_selftest` (spec 111 T003): the three tables of the device self-test exist
//! in a new vault and in one from before the migration, they are `_no_sync`, and the registry splits
//! them so that "delete all results" cannot end a declaration.

// These tests read `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use haex_crdt::rusqlite::params;

use super::migrations_extensions_tests::has_hlc_column;
use super::migrations_tests::{column_names, open, table_exists};
use crate::identity::haex_migration_source;
use crate::local_data::clear_tables::{delete_rows, tables_of};
use crate::local_data::registry::{class_of, kind_of_table};
use crate::local_data::{Class, KindId};

const STATE: &str = "selftest_state_no_sync";
const RUNS: &str = "selftest_runs_no_sync";
const RESULTS: &str = "selftest_results_no_sync";

fn insert_run(conn: &haex_crdt::rusqlite::Connection, run_id: &str) {
    conn.execute(
        "INSERT INTO selftest_runs_no_sync (run_id, started_at_ms, state, vault_kind) \
         VALUES (?1, 1, 'running', 'declared')",
        params![run_id],
    )
    .expect("insert run");
}

fn insert_result(conn: &haex_crdt::rusqlite::Connection, run_id: &str, seq: i64) {
    conn.execute(
        "INSERT INTO selftest_results_no_sync \
         (run_id, seq, suite, check_id, name, outcome, duration_ms, judged, source) \
         VALUES (?1, ?2, 'platform', 'p.one', 'One', 'passed', 3, 0, 'app')",
        params![run_id, seq],
    )
    .expect("insert result");
}

#[tokio::test]
async fn the_tables_exist_in_a_new_vault_and_are_not_tracked() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "selftest", true, haex_migration_source());
        for table in [STATE, RUNS, RESULTS] {
            assert!(table_exists(&db, table), "{table}");
            assert!(!has_hlc_column(&db, table), "{table} is not tracked");
        }
        assert_eq!(
            column_names(&db, STATE),
            [
                "id",
                "declared",
                "declared_at_ms",
                "reference_device",
                "level_before",
                "active_run"
            ]
        );
        assert_eq!(
            column_names(&db, RUNS),
            [
                "run_id",
                "started_at_ms",
                "ended_at_ms",
                "state",
                "vault_kind",
                "summary_json",
                "environment_json",
                "report_file"
            ]
        );
        assert_eq!(
            column_names(&db, RESULTS),
            [
                "run_id",
                "seq",
                "suite",
                "check_id",
                "name",
                "outcome",
                "duration_ms",
                "detail",
                "tried",
                "value",
                "unit",
                "target",
                "judged",
                "source"
            ]
        );
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn a_vault_from_before_the_migration_gets_the_tables() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "selftest", true, haex_migration_source());
        // A vault from before the migration has no tables of it and no journal row: take them
        // away through the raw connection and open the vault again.
        db.with_connection(|conn| {
            for table in [RESULTS, RUNS, STATE] {
                conn.execute(&format!("DROP TABLE {table}"), [])?;
            }
            conn.execute(
                "DELETE FROM haex_app_migrations_no_sync WHERE migration_name = ?1",
                params!["0076_selftest"],
            )?;
            Ok(())
        })
        .expect("rewind to before the migration");
        assert!(!table_exists(&db, STATE));
        drop(db);

        let db = open(dir.path(), "selftest", false, haex_migration_source());
        for table in [STATE, RUNS, RESULTS] {
            assert!(table_exists(&db, table), "{table}");
        }
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn the_state_has_exactly_one_row_and_a_second_is_refused() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "selftest", true, haex_migration_source());
        db.with_connection(|conn| {
            let (declared, reference, active): (i64, i64, Option<String>) = conn.query_row(
                "SELECT declared, reference_device, active_run FROM selftest_state_no_sync",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            assert_eq!((declared, reference, active), (0, 0, None));
            let second = conn.execute(
                "INSERT INTO selftest_state_no_sync (id, declared, reference_device) VALUES (2, 1, 0)",
                [],
            );
            assert!(second.is_err(), "a second state row is refused");
            Ok(())
        })
        .expect("state");
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn deleting_a_run_deletes_its_results() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "selftest", true, haex_migration_source());
        db.with_connection(|conn| {
            conn.execute_batch("PRAGMA foreign_keys = ON")?;
            insert_run(conn, "r1");
            insert_result(conn, "r1", 1);
            insert_result(conn, "r1", 2);
            assert!(
                conn.execute(
                    "INSERT INTO selftest_results_no_sync \
                     (run_id, seq, suite, check_id, name, outcome, duration_ms, judged, source) \
                     VALUES ('r1', 1, 'platform', 'p.one', 'One', 'passed', 3, 0, 'app')",
                    [],
                )
                .is_err(),
                "(run_id, seq) is the key"
            );
            conn.execute("DELETE FROM selftest_runs_no_sync WHERE run_id = 'r1'", [])?;
            let left: i64 =
                conn.query_row("SELECT COUNT(*) FROM selftest_results_no_sync", [], |r| {
                    r.get(0)
                })?;
            assert_eq!(left, 0, "the results went with the run");
            Ok(())
        })
        .expect("cascade");
    })
    .await
    .expect("join");
}

#[test]
fn the_registry_puts_runs_and_results_in_self_test_and_the_state_in_a_protected_kind() {
    assert_eq!(kind_of_table(RUNS), Some(KindId::new("self-test")));
    assert_eq!(kind_of_table(RESULTS), Some(KindId::new("self-test")));
    assert_eq!(kind_of_table(STATE), Some(KindId::new("self-test-state")));
    assert_eq!(class_of(&KindId::new("self-test")), Some(Class::Clearable));
    assert_eq!(
        class_of(&KindId::new("self-test-state")),
        Some(Class::Protected)
    );
}

#[tokio::test]
async fn clearing_the_self_test_leaves_the_declaration() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "selftest", true, haex_migration_source());
        db.with_connection(|conn| {
            conn.execute(
                "UPDATE selftest_state_no_sync \
                 SET declared = 1, declared_at_ms = 5, reference_device = 1 WHERE id = 1",
                [],
            )?;
            insert_run(conn, "r1");
            insert_result(conn, "r1", 1);

            let tables = tables_of(conn, &KindId::new("self-test"))?;
            assert_eq!(tables.len(), 2, "runs and results only: {tables:?}");
            delete_rows(conn, &tables)?;

            let runs: i64 =
                conn.query_row("SELECT COUNT(*) FROM selftest_runs_no_sync", [], |r| {
                    r.get(0)
                })?;
            assert_eq!(runs, 0);
            let (declared, at, reference): (i64, i64, i64) = conn.query_row(
                "SELECT declared, declared_at_ms, reference_device FROM selftest_state_no_sync",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            assert_eq!((declared, at, reference), (1, 5, 1));
            Ok(())
        })
        .expect("clear");
    })
    .await
    .expect("join");
}
