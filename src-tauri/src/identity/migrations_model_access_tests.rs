//! Migration test for `0037_extension_model_access` (spec 055, data-model.md): a fresh vault ends
//! with the run-time limit of a model job on `extension_limits`. The rank table it created is
//! replaced by `0062_extension_default_model`.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and `pragma_*` directly, which the CRDT write path does not
// expose.
#![allow(clippy::disallowed_methods)]

use haex_crdt::Database;

use super::migrations_tests::{open, own_columns};
use crate::identity::haex_migration_source;

fn assert_schema(db: &Database) {
    assert!(
        own_columns(db, "extension_limits").contains(&"model_job_timeout_ms".to_owned()),
        "the limits carry the run time of a model job"
    );
}

#[tokio::test]
async fn migration_0037_gives_a_fresh_vault_the_limit() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "model-access-fresh",
            true,
            haex_migration_source(),
        );
        assert_schema(&db);
    })
    .await
    .expect("join");
}
