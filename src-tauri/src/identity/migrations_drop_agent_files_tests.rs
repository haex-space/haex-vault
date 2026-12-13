//! Migration test for `0059_drop_agent_files` (spec 083 FR-033): a fresh vault never has
//! `agent_file_permissions`.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and the delete log directly, which the CRDT write path does not
// expose.
#![allow(clippy::disallowed_methods)]

use super::migrations_tests::{open, table_exists};
use crate::identity::haex_migration_source;

#[tokio::test]
async fn a_fresh_vault_has_no_file_permissions_table() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "fresh-without-agent-files",
            true,
            haex_migration_source(),
        );
        assert!(!table_exists(&db, "agent_file_permissions"));
    })
    .await
    .expect("join");
}
