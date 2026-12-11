//! Migration test for `0027_passwords_owner` (spec 038, data-model.md, research R2): a genesis
//! vault has the column `owner`, and the update trigger of the entries tracks it.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and write rows directly, which the CRDT write path does not
// expose.
#![allow(clippy::disallowed_methods)]

use haex_crdt::Database;

use super::migrations_tests::{column_names, open};
use crate::identity::haex_migration_source;

const TABLE: &str = "haex_passwords_item_details";

fn update_trigger_sql(db: &Database) -> String {
    db.with_connection(|conn| {
        Ok(conn.query_row(
            "SELECT sql FROM sqlite_master \
             WHERE type = 'trigger' AND name = 'z_dirty_haex_passwords_item_details_update'",
            [],
            |r| r.get::<_, String>(0),
        )?)
    })
    .expect("the update trigger of the entries must exist")
}

#[tokio::test]
async fn migration_0027_gives_a_fresh_vault_the_owner_column() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "owner-fresh", true, haex_migration_source());
        assert!(column_names(&db, TABLE).contains(&"owner".to_string()));
        assert!(
            update_trigger_sql(&db).contains("owner"),
            "owner must be tracked"
        );
    })
    .await
    .expect("join");
}
