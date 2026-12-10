//! Migration test for `0056_drop_agent_grants` (spec 083 T072): a fresh vault never has
//! `haex_mcp_agent_grants` and has `haex_mcp_agents`.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and the delete log directly, which the CRDT write path does not
// expose.
#![allow(clippy::disallowed_methods)]

use super::migrations_tests::{open, table_exists};
use crate::identity::haex_migration_source;

#[tokio::test]
async fn a_fresh_vault_has_no_old_rights_table() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "fresh-without-agent-grants",
            true,
            haex_migration_source(),
        );
        assert!(!table_exists(&db, "haex_mcp_agent_grants"));
        assert!(table_exists(&db, "haex_mcp_agents"));
    })
    .await
    .expect("join");
}
