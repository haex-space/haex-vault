//! Migration 0021, which creates the sync tables and the vault identity.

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

#[tokio::test]
async fn migration_0021_keeps_the_placeholder_as_seed_without_delete_markers() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let placeholder = [11u8; 32];
        legacy_vault_with_placeholder(dir.path(), "sync-migration-upgrade", placeholder);

        let db = open(
            dir.path(),
            "sync-migration-upgrade",
            false,
            haex_migration_source(),
        );

        assert_eq!(stored_seed(&db), Some(placeholder.to_vec()));
        assert_eq!(count(&db, "SELECT COUNT(*) FROM vault_identity"), 0);
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM haex_deleted_rows WHERE table_name = 'vault_identity'"
            ),
            0,
            "rebuilding the identity table writes no delete marker"
        );
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn two_copies_of_a_legacy_vault_derive_the_same_identity() {
    tokio::task::spawn_blocking(|| {
        let first_dir = tempfile::tempdir().expect("tempdir");
        let second_dir = tempfile::tempdir().expect("tempdir");
        let placeholder = [12u8; 32];
        legacy_vault_with_placeholder(first_dir.path(), "sync-migration-copies", placeholder);
        std::fs::copy(
            first_dir.path().join("vault.db"),
            second_dir.path().join("vault.db"),
        )
        .expect("copy the vault file");

        let identity = |dir: &Path| {
            let db = open(dir, "sync-migration-copies", false, haex_migration_source());
            let installation =
                read_or_mint_installation_uuid(&installation_id_path(dir)).expect("installation");
            crate::sync::genesis::ensure_sync_state(&db, installation, false)
                .expect("sync state")
                .vault_pubkey
                .expect("the placeholder yields an identity")
        };
        let first = identity(first_dir.path());
        let second = identity(second_dir.path());

        let derived = crate::sync::keys::derive_vault_identity(&placeholder);
        assert_eq!(
            first, second,
            "research R3: every copy derives the same identity"
        );
        assert_eq!(
            first,
            crate::sync::signing::xonly_public_key(&derived).expect("public key")
        );
    })
    .await
    .expect("join");
}
