//! Migration test for `0050_voice_conversations` (spec 066, data-model.md, T039, T124): a fresh
//! vault ends with `chat_threads.origin` and the transcript table; the transcript is tracked by
//! haex-crdt without a UNIQUE constraint.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use haex_crdt::Database;

use super::migrations_extensions_tests::{has_hlc_column, unique_indexes};
use super::migrations_tests::{column_names, open, table_exists};
use crate::identity::haex_migration_source;

const TRANSCRIPT: &str = "voice_transcript_entries";

fn assert_schema(db: &Database) {
    assert!(table_exists(db, TRANSCRIPT), "{TRANSCRIPT} exists");
    assert!(
        has_hlc_column(db, TRANSCRIPT),
        "{TRANSCRIPT} is tracked by haex-crdt"
    );
    assert_eq!(
        unique_indexes(db, TRANSCRIPT),
        0,
        "equal seq values from two devices must not halt the sync"
    );
    let columns = column_names(db, TRANSCRIPT);
    for column in [
        "id",
        "thread_id",
        "seq",
        "spoken_at",
        "speaker",
        "kind",
        "text",
        "spoken_until",
        "outcome",
        "ref_id",
        "created_at",
    ] {
        assert!(
            columns.iter().any(|name| name == column),
            "{TRANSCRIPT}.{column}"
        );
    }
    assert!(
        column_names(db, "chat_threads")
            .iter()
            .any(|name| name == "origin"),
        "chat_threads.origin"
    );
}

#[tokio::test]
async fn migration_0050_gives_a_fresh_vault_origin_and_the_transcript() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "voice-fresh", true, haex_migration_source());
        assert_schema(&db);
    })
    .await
    .expect("join");
}
