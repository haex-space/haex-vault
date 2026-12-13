//! Migration test for `0065_haex_names` (spec 054): a vault created after the rename has only the
//! new names: the maintenance table has its new name, and the own contact is made in the app.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests write rows and read `sqlite_master` directly, which the CRDT write path does not
// expose.
#![allow(clippy::disallowed_methods)]

use super::migrations_tests::{open, table_exists};
use crate::identity::haex_migration_source;

#[tokio::test]
async fn a_vault_created_after_the_rename_has_only_the_new_names() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "names-new", true, haex_migration_source());
        assert!(table_exists(&db, "haex_maintenance_no_sync"));
        assert!(!table_exists(&db, "holzi_maintenance_no_sync"));
        let own_kind: String = db
            .with_connection(|conn| {
                Ok(conn.query_row(
                    "SELECT origin_kind FROM haex_contacts WHERE origin_caller = 'internal:self'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .expect("the own contact");
        assert_eq!(own_kind, "haex", "the own contact is made in the app");
    })
    .await
    .expect("join");
}
