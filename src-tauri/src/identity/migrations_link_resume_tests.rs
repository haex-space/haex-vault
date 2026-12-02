//! Migration tests for `0073_link_resume` (spec 106, data-model.md): a fresh vault and a vault from
//! before it end with the resume table and the added columns, old pending records keep NULL in the new
//! columns, and the resume table holds one row at most.

// These tests read `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use haex_crdt::rusqlite::params;
use haex_crdt::Database;

use super::migrations_tests::{column_names, migration_source_before, open, table_exists};
use crate::identity::haex_migration_source;

const MIGRATION: &str = "0073_link_resume";
const RESUME_COLUMNS: [&str; 8] = [
    "link_id",
    "host_endpoint",
    "host_addr",
    "resume_secret",
    "total",
    "done",
    "started_at",
    "refusals",
];
const PENDING_COLUMNS: [&str; 3] = ["peer_name", "plan_total", "plan_done"];

fn assert_schema(db: &Database) {
    assert!(table_exists(db, "link_join_resume_no_sync"));
    let columns = column_names(db, "link_join_resume_no_sync");
    assert_eq!(columns, RESUME_COLUMNS, "the columns of data-model.md");
    let pending = column_names(db, "pending_links_no_sync");
    for column in PENDING_COLUMNS {
        assert!(pending.iter().any(|name| name == column), "{column}");
    }
}

fn insert_resume(db: &Database, link: u8) -> haex_crdt::Result<usize> {
    db.with_connection(|conn| {
        Ok(conn.execute(
            "INSERT INTO link_join_resume_no_sync \
               (link_id, host_endpoint, host_addr, resume_secret, total, done, started_at, refusals) \
             VALUES (?1, ?2, ?3, ?4, 100, 0, 1, 0)",
            params![
                vec![link; 32],
                vec![2u8; 32],
                vec![3u8; 8],
                vec![4u8; 32]
            ],
        )?)
    })
}

#[tokio::test]
async fn a_fresh_vault_has_the_resume_table_and_the_added_columns() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "resume-fresh", true, haex_migration_source());
        assert_schema(&db);
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn migration_0073_leaves_old_pending_records_without_name_or_plan() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "resume-upgrade",
            true,
            migration_source_before(MIGRATION),
        );
        assert!(!table_exists(&db, "link_join_resume_no_sync"));
        db.with_connection(|conn| {
            conn.execute(
                "INSERT INTO pending_links_no_sync \
                   (link_id, peer_device_pubkey, new_list_hash, new_list_payload, \
                    new_list_signature, role, resume_secret, state, created_at) \
                 VALUES (?1, ?2, ?3, x'00', ?4, 'linked', ?5, 'transferring', 5)",
                params![
                    vec![1u8; 32],
                    vec![2u8; 32],
                    vec![3u8; 32],
                    vec![4u8; 64],
                    vec![5u8; 32]
                ],
            )?;
            Ok(())
        })
        .expect("seed");
        drop(db);

        let db = open(dir.path(), "resume-upgrade", false, haex_migration_source());
        assert_schema(&db);
        let (name, total, done): (Option<String>, Option<i64>, Option<i64>) = db
            .with_connection(|conn| {
                Ok(conn.query_row(
                    "SELECT peer_name, plan_total, plan_done FROM pending_links_no_sync",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?)
            })
            .expect("read");
        assert_eq!((name, total, done), (None, None, None));
        drop(db);

        // The migration runs once: opening the migrated vault again changes nothing.
        let again = open(dir.path(), "resume-upgrade", false, haex_migration_source());
        assert_schema(&again);
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn the_resume_table_holds_one_row_at_most_and_checks_the_key_lengths() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "resume-single", true, haex_migration_source());

        insert_resume(&db, 1).expect("the first row");
        assert!(insert_resume(&db, 9).is_err(), "a second row is refused");

        let short = db.with_connection(|conn| {
            Ok(conn.execute(
                "UPDATE link_join_resume_no_sync SET resume_secret = x'0102'",
                [],
            )?)
        });
        assert!(short.is_err(), "a secret of another length is refused");
    })
    .await
    .expect("join");
}
