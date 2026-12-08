//! Migration tests for `0075_message_history` (spec 117 T003): the table of kept toasts exists in a
//! new vault and in one from before the migration, and a write to it is no sync change.

// These tests read `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use haex_crdt::rusqlite::params;

use super::migrations_extensions_tests::has_hlc_column;
use super::migrations_tests::{column_names, migration_source_before, open, table_exists};
use crate::identity::haex_migration_source;

const TABLE: &str = "haex_message_history_no_sync";
const INDEX: &str = "haex_message_history_no_sync_device_last_at";

fn count(db: &haex_crdt::Database, sql: &str, arg: &str) -> i64 {
    db.with_connection(|conn| Ok(conn.query_row(sql, params![arg], |r| r.get(0))?))
        .expect("count")
}

#[tokio::test]
async fn the_table_and_its_index_exist_in_a_new_vault() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "message-history", true, haex_migration_source());
        assert!(table_exists(&db, TABLE));
        assert_eq!(
            column_names(&db, TABLE),
            [
                "id",
                "vault_device_uuid",
                "kind",
                "title",
                "description",
                "origin",
                "first_at",
                "last_at",
                "repeats"
            ]
        );
        assert!(!has_hlc_column(&db, TABLE), "the table is not tracked");
        let index_columns: Vec<String> = db
            .with_connection(|conn| {
                let mut stmt =
                    conn.prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")?;
                let rows = stmt.query_map(params![INDEX], |r| r.get::<_, String>(0))?;
                Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
            })
            .expect("index columns");
        assert_eq!(
            index_columns,
            ["vault_device_uuid", "last_at"],
            "index {INDEX}"
        );
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn a_vault_from_before_the_migration_gets_the_table() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let before = migration_source_before("0075_message_history");
        let db = open(dir.path(), "message-history", true, before);
        assert!(!table_exists(&db, TABLE));
        drop(db);

        let db = open(
            dir.path(),
            "message-history",
            false,
            haex_migration_source(),
        );
        assert!(table_exists(&db, TABLE));
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn a_write_to_the_table_creates_no_sync_change() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "message-history", true, haex_migration_source());
        let dirty = || -> i64 {
            db.with_connection(|conn| {
                Ok(conn.query_row(
                    "SELECT COUNT(*) FROM haex_crdt_dirty_tables_no_sync",
                    [],
                    |r| r.get(0),
                )?)
            })
            .expect("count dirty tables")
        };
        let before = dirty();
        db.with_connection(|conn| {
            conn.execute(
                "INSERT INTO haex_message_history_no_sync \
                 (id, vault_device_uuid, kind, title, description, origin, first_at, last_at, repeats) \
                 VALUES ('t1', 'device', 'error', 'Title', NULL, 'files', ?1, ?1, 1)",
                params![1_i64],
            )?;
            Ok(())
        })
        .expect("write");
        assert_eq!(dirty(), before, "the write marked a table dirty");
        let triggers = count(
            &db,
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' AND tbl_name = ?1",
            TABLE,
        );
        assert_eq!(triggers, 0, "no trigger tracks the table");
    })
    .await
    .expect("join");
}
