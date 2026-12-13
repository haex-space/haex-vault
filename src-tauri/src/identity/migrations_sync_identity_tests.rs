//! Migration 0021, which creates the sync tables and the vault identity. The test checks that a
//! fresh vault has the sync tables and an empty identity: no private key column, no row and no
//! stored seed.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

use super::*;

#[tokio::test]
async fn migration_0021_gives_a_fresh_vault_the_sync_tables_and_an_empty_identity() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "sync-migration-fresh",
            true,
            haex_migration_source(),
        );
        for table in SYNC_TABLES {
            assert!(table_exists(&db, table), "{table} is created by 0021");
        }
        let columns = column_names(&db, "vault_identity");
        assert!(columns.contains(&"pubkey".to_string()));
        assert!(!columns.contains(&"privkey".to_string()), "{columns:?}");
        assert!(
            columns.contains(&"haex_hlc_no_sync".to_string()),
            "the rebuilt table stays a CRDT table"
        );
        assert_eq!(count(&db, "SELECT COUNT(*) FROM vault_identity"), 0);
        assert_eq!(stored_seed(&db), None);
    })
    .await
    .expect("join");
}
