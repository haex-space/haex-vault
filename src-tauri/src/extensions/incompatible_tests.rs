// The tests build an extension table from before the key rule on the raw connection.
#![allow(clippy::disallowed_methods)]

use std::sync::Arc;

use haex_crdt::{AuthContext, Authorization, Database, GuardedWriteOptions, SqlGuard};

use super::*;
use crate::extensions::sql::test_support::{own, t};
use crate::storage::query;
use crate::sync::replica::synced_tables;
use crate::sync::test_support::open_vault;

/// A vault under `dir` whose extension owns `t:pairs`, keyed by two columns and synced, as an
/// extension installed before haex-crdt 0.6 left it, and the synced `t:pages`.
fn vault_with_a_pair_table(dir: &std::path::Path) {
    let db = open_vault(dir);
    ddl(
        &db,
        &["CREATE TABLE t:pages (id TEXT PRIMARY KEY NOT NULL, body TEXT)"],
    );
    let sql = t(
        "CREATE TABLE t:pairs (a TEXT NOT NULL, b TEXT NOT NULL, v TEXT, \
           haex_hlc_no_sync TEXT, haex_column_hlcs_no_sync TEXT, haex_column_sigs_no_sync TEXT, \
           PRIMARY KEY (a, b)); \
         INSERT INTO t:pairs (a, b, v) VALUES ('x', 'y', 'kept'), ('x', 'z', 'also kept');",
    );
    db.with_connection(|conn| Ok(conn.execute_batch(&sql)?))
        .expect("the old table");
}

/// Runs `statements` (with `t:` for the own prefix) as an extension migration does.
fn ddl(db: &Database, statements: &[&str]) {
    let guard = SqlGuard {
        authorizer: Arc::new(|_: &AuthContext<'_>| Authorization::Allow),
        progress: None,
        max_value_bytes: None,
    };
    let statements: Vec<String> = statements.iter().map(|sql| t(sql)).collect();
    db.write_guarded_with(
        &guard,
        GuardedWriteOptions {
            schema_mode: true,
            local: false,
        },
        |tx| {
            for sql in &statements {
                tx.execute(sql, &[])?;
            }
            Ok(())
        },
    )
    .expect("ddl");
}

fn count(db: &Database, sql: &str) -> i64 {
    let sql = t(sql);
    query::read(db, |r| r.query_row(&sql, &[], |row| row.get(0)))
        .expect("count")
        .unwrap_or(0)
}

fn owns(db: &Database) -> bool {
    query::read(db, |r| owns_one(r, &own())).expect("read")
}

#[test]
fn a_synced_extension_table_keyed_by_two_columns_stays_on_the_device_out_of_the_sync() {
    let dir = tempfile::tempdir().expect("tempdir");
    vault_with_a_pair_table(dir.path());

    // haex-crdt 0.6 refuses to open a store with such a synced table.
    let db = open_vault(dir.path());
    assert_eq!(
        count(&db, "SELECT count(*) FROM t:pairs"),
        2,
        "the rows stay"
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM t:pairs WHERE a = 'x' AND b = 'y' AND v = 'kept'"
        ),
        1
    );
    let synced = query::read(&db, |r| synced_tables(r)).expect("synced tables");
    assert!(!synced.contains(&t("t:pairs")), "out of the sync");
    assert!(
        synced.contains(&t("t:pages")),
        "the other table still syncs"
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 't:pairs'"
        ),
        0,
        "no CRDT triggers"
    );
    assert!(owns(&db), "the extension does not start");

    drop(db);
    let db = open_vault(dir.path());
    assert_eq!(
        count(&db, "SELECT count(*) FROM t:pairs"),
        2,
        "a second open"
    );
}

#[test]
fn a_synced_extension_table_keyed_by_a_foreign_key_stays_out_of_the_sync() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open_vault(dir.path());
    ddl(
        &db,
        &[
            "CREATE TABLE t:parents (id TEXT PRIMARY KEY NOT NULL)",
            "CREATE TABLE t:children (id TEXT PRIMARY KEY NOT NULL REFERENCES t:parents(id))",
            "INSERT INTO t:parents (id) VALUES ('parent')",
            "INSERT INTO t:children (id) VALUES ('parent')",
        ],
    );
    drop(db);

    let reopened = open_vault(dir.path());

    assert_eq!(count(&reopened, "SELECT count(*) FROM t:children"), 1);
    let synced = query::read(&reopened, |r| synced_tables(r)).expect("synced tables");
    assert!(!synced.contains(&t("t:children")), "out of the sync");
}

#[test]
fn a_new_version_that_moves_the_rows_into_a_table_keyed_by_id_starts_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    vault_with_a_pair_table(dir.path());
    let db = open_vault(dir.path());
    assert!(owns(&db));

    ddl(
        &db,
        &[
            "CREATE TABLE t:pairs_by_id (id TEXT PRIMARY KEY NOT NULL, a TEXT NOT NULL, \
             b TEXT NOT NULL, v TEXT, UNIQUE (a, b))",
            "INSERT INTO t:pairs_by_id (id, a, b, v) \
             SELECT crdt_derived_id('6f1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d', a, b), a, b, \
             CASE WHEN b = 'z' THEN 'moved' ELSE v END \
             FROM t:pairs",
            "DROP TABLE t:pairs",
        ],
    );
    assert!(!owns(&db), "nothing of the extension is out of the sync");
    assert_eq!(count(&db, "SELECT count(*) FROM t:pairs_by_id"), 2);
    assert_eq!(
        count(&db, "SELECT count(*) FROM t:pairs_by_id WHERE v = 'moved'"),
        1,
        "the move may change values on the way"
    );
    let synced = query::read(&db, |r| synced_tables(r)).expect("synced tables");
    assert!(synced.contains(&t("t:pairs_by_id")));
}

#[test]
fn a_device_local_table_or_one_of_another_extension_does_not_count() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open_vault(dir.path());
    let sql = format!(
        "{}; CREATE TABLE other_core_table (a TEXT, b TEXT, PRIMARY KEY (a, b));",
        t("CREATE TABLE t:cache_no_sync (a TEXT, b TEXT, PRIMARY KEY (a, b))")
    );
    db.with_connection(|conn| Ok(conn.execute_batch(&sql)?))
        .expect("tables");
    assert!(!owns(&db));
}
