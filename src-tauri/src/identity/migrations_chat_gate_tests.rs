//! Migration test for `0070_chat_gate` (spec 099, data-model.md): a fresh vault ends with the new
//! columns of `chat_threads` and of the block list, the gate decisions table (tracked) and the
//! notice tables, and the notices stay on the device.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use haex_crdt::Database;

use super::migrations_extensions_tests::has_hlc_column;
use super::migrations_tests::{column_names, open, table_exists};
use crate::identity::haex_migration_source;

const THREAD_COLUMNS: [&str; 3] = ["request_first_at", "request_last_at", "peer_blocked_at"];

fn assert_schema(db: &Database) {
    let threads = column_names(db, "chat_threads");
    for column in THREAD_COLUMNS {
        assert!(
            threads.iter().any(|name| name == column),
            "chat_threads.{column}"
        );
    }
    assert!(column_names(db, "haex_contacts_blocked_vaults")
        .iter()
        .any(|name| name == "card"));
    assert!(
        has_hlc_column(db, "chat_threads"),
        "chat_threads stays tracked"
    );
    assert!(
        has_hlc_column(db, "haex_contacts_blocked_vaults"),
        "the block list stays tracked"
    );
    assert!(table_exists(db, "chat_gate_notices_no_sync"));
    assert!(table_exists(db, "chat_gate_answer_sequences_no_sync"));
    assert!(table_exists(db, "chat_gate_received_answers_no_sync"));
    assert!(table_exists(db, "haex_contacts_gate_decisions"));
    assert!(has_hlc_column(db, "haex_contacts_gate_decisions"));
    assert!(column_names(db, "chat_gate_notices_no_sync")
        .iter()
        .any(|name| name == "sequence"));
    assert!(column_names(db, "chat_gate_notices_no_sync")
        .iter()
        .any(|name| name == "revision"));
    assert!(column_names(db, "chat_gate_received_answers_no_sync")
        .iter()
        .any(|name| name == "revision"));
    assert!(
        !has_hlc_column(db, "chat_gate_notices_no_sync"),
        "the notices stay on the device"
    );
}

#[tokio::test]
async fn migration_0070_gives_a_fresh_vault_the_gate_schema() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "gate-fresh", true, haex_migration_source());
        assert_schema(&db);
    })
    .await
    .expect("join");
}
