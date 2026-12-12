//! Migration test for `0047_agent_browser` (spec 065, T010): a fresh vault gets the table of the
//! agent browser, and haex-crdt does not track it.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and `pragma_*` directly, which the CRDT write path does not
// expose.
#![allow(clippy::disallowed_methods)]

use haex_crdt::rusqlite::params;
use haex_crdt::Database;

use super::migrations_extensions_tests::has_hlc_column;
use super::migrations_tests::{open, table_exists};
use crate::identity::haex_migration_source;

/// The table of [`AGENT_BROWSER_0047`].
const TABLE: &str = "haex_agent_browser_no_sync";

fn columns(db: &Database) -> Vec<String> {
    db.with_connection(|conn| {
        let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")?;
        let rows = stmt.query_map(params![TABLE], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .expect("read")
}

fn assert_schema(db: &Database) {
    assert!(table_exists(db, TABLE), "the table exists");
    assert!(!has_hlc_column(db, TABLE), "the table stays on the device");
    assert_eq!(
        columns(db),
        ["vault_device_uuid", "browser_path", "created_at"]
    );
}

#[tokio::test]
async fn migration_0047_gives_a_fresh_vault_the_agent_browser_table() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "agent-browser-fresh",
            true,
            haex_migration_source(),
        );
        assert_schema(&db);
    })
    .await
    .expect("join");
}
