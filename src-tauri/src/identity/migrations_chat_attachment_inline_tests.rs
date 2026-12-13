//! Migration test for `0067_chat_attachment_inline` (spec 072 FR-012): a fresh vault ends with
//! `chat_attachments.inline`, and `chat_attachments` stays tracked by haex-crdt.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use super::migrations_extensions_tests::has_hlc_column;
use super::migrations_tests::{column_names, open};
use crate::identity::haex_migration_source;

#[tokio::test]
async fn migration_0067_gives_a_fresh_vault_the_inline_column() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "inline-fresh", true, haex_migration_source());
        assert!(column_names(&db, "chat_attachments")
            .iter()
            .any(|name| name == "inline"));
        assert!(
            has_hlc_column(&db, "chat_attachments"),
            "chat_attachments stays tracked by haex-crdt"
        );
    })
    .await
    .expect("join");
}
