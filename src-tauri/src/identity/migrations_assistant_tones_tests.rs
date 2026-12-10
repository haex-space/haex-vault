//! Migration test for `0051_assistant_tones` (spec 066 FR-045a, T156): a fresh vault ends with
//! `haex_assistant_tones`, tracked by haex-crdt without a UNIQUE constraint.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and `pragma_*` directly.
#![allow(clippy::disallowed_methods)]

use haex_crdt::Database;

use super::migrations_extensions_tests::{has_hlc_column, unique_indexes};
use super::migrations_tests::{column_names, open, table_exists};
use crate::identity::haex_migration_source;

const TONES: &str = "haex_assistant_tones";

fn assert_schema(db: &Database) {
    assert!(table_exists(db, TONES), "{TONES} exists");
    assert!(has_hlc_column(db, TONES), "{TONES} is tracked by haex-crdt");
    assert_eq!(
        unique_indexes(db, TONES),
        0,
        "a UNIQUE conflict would halt the sync"
    );
    let columns = column_names(db, TONES);
    for column in [
        "id",
        "name",
        "duration_ms",
        "sample_rate",
        "sha256",
        "sound",
        "created_at",
    ] {
        assert!(
            columns.iter().any(|name| name == column),
            "{TONES}.{column}"
        );
    }
}

#[tokio::test]
async fn migration_0051_gives_a_fresh_vault_the_tone_table() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "tones-fresh", true, haex_migration_source());
        assert_schema(&db);
    })
    .await
    .expect("join");
}
