//! Migration test for `0057_agent_memberships` (spec 083 FR-006): a fresh vault has the lookup
//! index by subject on the member rows.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` directly, which the CRDT write path does not expose.
#![allow(clippy::disallowed_methods)]

use haex_crdt::rusqlite::params;

use super::migrations_tests::open;
use crate::identity::haex_migration_source;

const INDEX: &str = "haex_agent_profile_members_subject";

fn index_exists(db: &haex_crdt::Database, name: &str) -> bool {
    db.with_connection(|conn| {
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
            params![name],
            |row| row.get::<_, i64>(0),
        )? > 0)
    })
    .expect("sqlite_master")
}

#[tokio::test]
async fn a_fresh_vault_has_the_subject_index() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "fresh-with-memberships",
            true,
            haex_migration_source(),
        );
        assert!(index_exists(&db, INDEX));
    })
    .await
    .expect("join");
}
