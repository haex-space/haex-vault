//! Migration test for `0088_backend_limits`: a fresh vault ends with the table of the limits of an
//! extension's backend, tracked by haex-crdt and without a UNIQUE constraint of its own.

// These tests read `sqlite_master` and `pragma_*` directly, which the CRDT write path does not
// expose.
#![allow(clippy::disallowed_methods)]

use super::migrations_extensions_tests::{has_hlc_column, unique_indexes};
use super::migrations_tests::{open, own_columns, table_exists};
use crate::identity::haex_migration_source;

const TABLE: &str = "extension_backend_limits";

#[tokio::test]
async fn migration_0088_gives_a_fresh_vault_the_table_of_backend_limits() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "backend-limits-fresh",
            true,
            haex_migration_source(),
        );
        assert!(table_exists(&db, TABLE), "{TABLE} exists");
        assert!(
            has_hlc_column(&db, TABLE),
            "{TABLE} reaches every own device"
        );
        assert_eq!(
            unique_indexes(&db, TABLE),
            0,
            "{TABLE}: a UNIQUE constraint would halt the sync"
        );
        assert_eq!(
            own_columns(&db, TABLE),
            [
                "id",
                "extension_id",
                "vault_device_uuid",
                "wall_clock_ms",
                "memory_mib"
            ]
        );
    })
    .await
    .expect("join");
}
