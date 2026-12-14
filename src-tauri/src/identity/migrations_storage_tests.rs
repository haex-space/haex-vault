//! Migration tests for `0028_storage_connections` (spec 038, data-model.md, research R3) and
//! `0031_storage_protocols` (spec 050, data-model.md): a genesis vault ends with the three tables
//! (the connections with the columns of 0031 appended), the connections and storages tracked by
//! haex-crdt (they reach every own device, FR-006) and the test results not, and no synced table
//! with a UNIQUE constraint.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and `pragma_*` directly, which the CRDT write path does not
// expose.
#![allow(clippy::disallowed_methods)]

use haex_crdt::Database;

use super::migrations_extensions_tests::{has_hlc_column, unique_indexes};
use super::migrations_storage::{DEVICE_TABLES, SYNCED_TABLES};
use super::migrations_tests::{open, own_columns, table_exists};
use crate::identity::haex_migration_source;

const COLUMNS: [(&str, &[&str]); 3] = [
    (
        "haex_storage_connections",
        &[
            "id",
            "provider_name",
            "provider_kind",
            "endpoint",
            "endpoint_scope",
            "region",
            "addressing",
            "credentials_item_id",
            "created_at",
            "updated_at",
            "protocol",
            "host_key",
            "host_key_confirmed_at",
        ],
    ),
    (
        "haex_storages",
        &[
            "id",
            "connection_id",
            "name",
            "bucket",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "storage_tests_no_sync",
        &["storage_id", "tested_at", "outcome"],
    ),
];

fn assert_storage_schema(db: &Database) {
    assert_eq!(
        SYNCED_TABLES.len() + DEVICE_TABLES.len(),
        COLUMNS.len(),
        "every table of 0028 is listed once"
    );
    for (table, columns) in COLUMNS {
        assert!(table_exists(db, table), "{table} must exist after 0028");
        assert_eq!(own_columns(db, table), columns, "columns of {table}");
    }
    for table in SYNCED_TABLES {
        assert!(
            has_hlc_column(db, table),
            "{table} is vault-wide, so haex-crdt must track it"
        );
        assert_eq!(
            unique_indexes(db, table),
            0,
            "{table}: a UNIQUE constraint would halt the sync on a conflict"
        );
    }
    for table in DEVICE_TABLES {
        assert!(
            !has_hlc_column(db, table),
            "{table} is an observation of this device and must not be tracked"
        );
    }
}

#[tokio::test]
async fn migration_0028_gives_a_fresh_vault_the_storage_tables() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "storage-fresh", true, haex_migration_source());
        assert_storage_schema(&db);
    })
    .await
    .expect("join");
}
