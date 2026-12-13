//! Migration 0022, which creates the password tables. The tests check the tables of a fresh vault,
//! and that a binary that an attachment still links cannot be deleted.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

use super::*;

#[tokio::test]
async fn migration_0022_gives_a_fresh_vault_the_password_tables() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "passwords-migration-fresh",
            true,
            haex_migration_source(),
        );
        assert_passwords_schema(&db);
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn a_binary_that_an_attachment_still_links_cannot_be_deleted() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "passwords-migration-restrict",
            true,
            haex_migration_source(),
        );
        db.with_connection(|conn| {
            conn.execute(
                "INSERT INTO haex_passwords_item_details (id) VALUES ('item-1')",
                [],
            )?;
            conn.execute(
                "INSERT INTO haex_passwords_binaries (hash, data, size) VALUES ('h1', x'0102', 2)",
                [],
            )?;
            conn.execute(
                "INSERT INTO haex_passwords_item_binaries (id, item_id, binary_hash, file_name) \
                 VALUES ('l1', 'item-1', 'h1', 'a.txt')",
                [],
            )?;
            let refused = conn.execute("DELETE FROM haex_passwords_binaries WHERE hash = 'h1'", []);
            assert!(
                refused.is_err(),
                "ON DELETE RESTRICT must refuse deleting a linked binary (A4)"
            );
            // Without the link the binary can go.
            conn.execute(
                "DELETE FROM haex_passwords_item_binaries WHERE id = 'l1'",
                [],
            )?;
            conn.execute("DELETE FROM haex_passwords_binaries WHERE hash = 'h1'", [])?;
            Ok(())
        })
        .expect("restrict test");
    })
    .await
    .expect("join");
}
