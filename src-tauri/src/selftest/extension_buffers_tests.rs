//! Tests of the cleanup of what a run left in the tables of results of extensions (spec 111,
//! contracts/test-extension.md): at the start of a vault session every buffer is emptied, and
//! deleting a run deletes its buffered rows too.

use std::sync::Arc;

use haex_crdt::rusqlite::{params, Connection};

use super::cleanup::at_start;
use super::extension_buffers::delete_buffered;
use super::guard::RunGuard;
use super::run_ops::delete_run;
use super::test_support::{turn_async, FakeLevel};
use crate::diagnostic_log::level::LogLevel;
use crate::instances::vault_paths::VaultPaths;
use crate::local_data::clear::ClearEnv;
use crate::local_data::folders::Roots;
use crate::passwords::test_support::open_test_vault;
use crate::vault_gate::{VaultDb, VaultGate};

const BUFFER: &str = "aa11__selftest__selftest_results_no_sync";
const OTHER_BUFFER: &str = "bb22__probe__selftest_results_no_sync";

fn tables(conn: &Connection) {
    conn.execute_batch(&format!(
        "CREATE TABLE \"{BUFFER}\" (run_id TEXT, seq INTEGER);
         CREATE TABLE \"{OTHER_BUFFER}\" (run_id TEXT, seq INTEGER);
         CREATE TABLE \"cc33__notes__selftest_results_no_sync\" (seq INTEGER);
         CREATE TABLE \"aa11__selftest__notes\" (run_id TEXT);
         CREATE TABLE IF NOT EXISTS selftest_results_no_sync_probe (run_id TEXT);"
    ))
    .expect("tables");
    for table in [
        BUFFER,
        OTHER_BUFFER,
        "aa11__selftest__notes",
        "selftest_results_no_sync_probe",
    ] {
        for run in ["run-a", "run-b"] {
            conn.execute(
                &format!("INSERT INTO \"{table}\" (run_id) VALUES (?1)"),
                params![run],
            )
            .expect("row");
        }
    }
    conn.execute(
        "INSERT INTO \"cc33__notes__selftest_results_no_sync\" (seq) VALUES (1)",
        params![],
    )
    .expect("row");
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT count(*) FROM \"{table}\""), [], |r| {
        r.get(0)
    })
    .expect("count")
}

#[test]
fn the_rows_of_one_run_go_from_every_buffer_and_nothing_else() {
    let conn = Connection::open_in_memory().expect("db");
    tables(&conn);

    let deleted = delete_buffered(&conn, Some("run-a")).expect("deleted");

    assert_eq!(deleted, 2);
    assert_eq!(count(&conn, BUFFER), 1);
    assert_eq!(count(&conn, OTHER_BUFFER), 1);
    assert_eq!(count(&conn, "aa11__selftest__notes"), 2);
    assert_eq!(count(&conn, "selftest_results_no_sync_probe"), 2);
    assert_eq!(count(&conn, "cc33__notes__selftest_results_no_sync"), 1);
}

#[test]
fn without_a_run_every_buffer_is_emptied() {
    let conn = Connection::open_in_memory().expect("db");
    tables(&conn);

    let deleted = delete_buffered(&conn, None).expect("deleted");

    assert_eq!(deleted, 4);
    assert_eq!(count(&conn, BUFFER), 0);
    assert_eq!(count(&conn, OTHER_BUFFER), 0);
    assert_eq!(count(&conn, "aa11__selftest__notes"), 2);
    assert_eq!(count(&conn, "cc33__notes__selftest_results_no_sync"), 1);
}

#[allow(clippy::disallowed_methods)]
fn vault() -> (tempfile::TempDir, VaultDb) {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    vault
        .with_connection(|conn| {
            tables(conn);
            Ok(())
        })
        .expect("buffers");
    (dir, vault)
}

#[allow(clippy::disallowed_methods)]
fn buffered(vault: &VaultDb, table: &str) -> i64 {
    vault
        .with_connection(|conn| Ok(count(conn, table)))
        .expect("count")
}

#[tokio::test]
async fn the_start_of_a_session_empties_what_runs_left_in_the_buffers() {
    let _turn = turn_async().await;
    let (_dir, vault) = vault();
    let scratch = tempfile::tempdir().expect("scratch");

    let cleaned = at_start(
        &vault,
        scratch.path(),
        &*FakeLevel::at(LogLevel::Standard),
        99,
    )
    .await
    .expect("cleanup");

    assert_eq!(cleaned.buffered_removed, 4);
    assert_eq!(buffered(&vault, BUFFER), 0);
    assert_eq!(buffered(&vault, OTHER_BUFFER), 0);
}

#[tokio::test]
async fn deleting_a_run_deletes_its_rows_left_in_the_buffers() {
    let _turn = turn_async().await;
    let (dir, vault) = vault();
    let roots = Roots {
        vaults: VaultPaths::new(dir.path().join("data")),
        app_cache: dir.path().join("cache"),
        vault: Some("test".to_owned()),
    };

    delete_run(
        &ClearEnv::standard(&vault, &roots),
        &RunGuard::new(),
        "run-a",
        None,
    )
    .expect("deleted");

    assert_eq!(buffered(&vault, BUFFER), 1);
    assert_eq!(buffered(&vault, OTHER_BUFFER), 1);
}
