//! Migration test for `0082_chat_attachment_share` (spec 125): a fresh vault ends with the columns of
//! a share card, and `chat_attachments` stays tracked by haex-crdt.

// These tests read `pragma_*` directly, below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use super::migrations_extensions_tests::has_hlc_column;
use super::migrations_tests::{column_names, open};
use crate::identity::haex_migration_source;

#[tokio::test]
async fn migration_0082_gives_a_vault_the_columns_of_a_share_card() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "share-card", true, haex_migration_source());
        let columns = column_names(&db, "chat_attachments");
        for wanted in ["share_id", "share_device"] {
            assert!(
                columns.iter().any(|name| name == wanted),
                "{wanted} is missing in {columns:?}"
            );
        }
        assert!(
            has_hlc_column(&db, "chat_attachments"),
            "chat_attachments stays tracked by haex-crdt"
        );
    })
    .await
    .expect("join");
}
