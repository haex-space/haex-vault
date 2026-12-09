//! A copy of a vault file opened as another device (spec 112, edge case; ADR 0001): what is
//! device-local in the file is data of the device that opens it, listed there and deletable there,
//! and deleting it there leaves the first vault as it was.

// The test fills tables of a migrated vault on its raw connection and copies the vault file.
#![allow(clippy::disallowed_methods)]

use std::fs;

use super::clear::{authorize, clear_kind, ClearEnv};
use super::folders::Roots;
use super::list_tests::{fixture, insert_rows, kind, open_vault};
use super::overview::{assemble, folder_facts, table_facts, LocalDataOverview};
use super::owner::owner_of;
use crate::instances::vault_paths::VaultPaths;
use haex_crdt::Database;

const VAULT: &str = "list-test";

fn count(db: &Database, table: &str) -> i64 {
    db.with_connection(|conn| {
        Ok(
            conn.query_row(&format!("SELECT COUNT(*) FROM \"{table}\""), [], |r| {
                r.get(0)
            })?,
        )
    })
    .expect("count")
}

fn list(db: &Database, roots: &Roots) -> LocalDataOverview {
    let tables = db.read(|conn| Ok(table_facts(conn)?)).expect("table facts");
    assemble(&tables, &folder_facts(roots).expect("folder facts"))
}

#[test]
fn the_device_local_data_of_a_copied_vault_is_deletable_on_the_new_device_and_the_first_copy_stays()
{
    let first = fixture();
    first
        .db
        .with_connection(|conn| {
            insert_rows(conn, "haex_mcp_agent_log_no_sync", 40, "agent");
            insert_rows(conn, "storage_tests_no_sync", 3, "protected");
            // The copy must hold every row: fold the write-ahead log into the file.
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            Ok(())
        })
        .expect("fill and checkpoint");

    // The second device: a folder of its own, the vault file copied in.
    let other_dir = tempfile::tempdir().expect("second device");
    let other_paths = VaultPaths::new(other_dir.path().join("data"));
    let other_folder = other_paths.folder(VAULT);
    fs::create_dir_all(&other_folder).expect("vault folder");
    fs::copy(first.paths.database(VAULT), other_paths.database(VAULT))
        .expect("copy the vault file");
    let other_cache = other_dir.path().join("cache");
    fs::create_dir_all(&other_cache).expect("cache");
    let other_roots = Roots {
        vaults: other_paths.clone(),
        app_cache: other_cache,
        vault: Some(VAULT.to_owned()),
    };
    let other = open_vault(&other_paths);

    let listed = list(&other, &other_roots);
    let log = kind(&listed, "agent-log");
    assert!(
        log.can_clear,
        "the copied rows are data of this device: {log:?}"
    );
    assert!(
        !kind(&listed, "storage-tests").can_clear,
        "a protected kind stays protected on the copy"
    );

    let target = authorize("agent-log").expect("clearable");
    let report = clear_kind(
        &ClearEnv::standard(&other, &other_roots),
        &target,
        owner_of("agent-log"),
    )
    .expect("delete on the second device");

    assert!(report.left.is_empty(), "{report:?}");
    assert_eq!(count(&other, "haex_mcp_agent_log_no_sync"), 0);
    assert_eq!(count(&other, "storage_tests_no_sync"), 3);
    assert_eq!(
        count(&first.db, "haex_mcp_agent_log_no_sync"),
        40,
        "the first vault is unchanged"
    );
    assert_eq!(count(&first.db, "storage_tests_no_sync"), 3);
}
