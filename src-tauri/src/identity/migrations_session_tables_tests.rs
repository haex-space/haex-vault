//! Migration 0020, which gives a vault the session tables and drops the older ones. The test checks
//! that a fresh vault has the session tables only, queues the one-time VACUUM and has no delete
//! markers for the old tables.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

use super::*;

#[tokio::test]
async fn migration_0020_gives_a_fresh_vault_the_session_tables_only() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "wm-session-migration-fresh",
            true,
            haex_migration_source(),
        );
        assert_current_schema(&db);
        assert_eq!(delete_markers_for_legacy_tables(&db), 0);
    })
    .await
    .expect("join");
}
