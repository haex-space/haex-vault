//! Migration test for `0040_device_peer_schema` (spec 059, data-model.md): a fresh vault ends with
//! the three device-local columns on `device_presence_no_sync`.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `pragma_*` and write a presence row directly, which the CRDT write path does
// not expose.
#![allow(clippy::disallowed_methods)]

use haex_crdt::Database;

use super::migrations_tests::open;
use crate::identity::haex_migration_source;

const COLUMNS: [&str; 3] = ["peer_protocol", "peer_migration", "peer_trigger"];

fn columns(db: &Database) -> Vec<String> {
    db.with_connection(|conn| {
        let mut stmt =
            conn.prepare("SELECT name FROM pragma_table_info('device_presence_no_sync')")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .expect("read columns")
}

#[tokio::test]
async fn migration_0040_gives_a_fresh_vault_the_peer_schema_columns() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "peer-schema-fresh",
            true,
            haex_migration_source(),
        );
        let present = columns(&db);
        for column in COLUMNS {
            assert!(present.iter().any(|c| c == column), "{column} exists");
        }
    })
    .await
    .expect("join");
}
