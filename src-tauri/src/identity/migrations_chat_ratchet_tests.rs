//! Migration test for `0063_chat_ratchet` (spec 095, data-model.md): a fresh vault ends with the
//! ratchet tables, none of them tracked by haex-crdt, and the outbox has the new columns
//! `awaiting`, `accepted_at` and `resends`.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use haex_crdt::Database;

use super::migrations_extensions_tests::has_hlc_column;
use super::migrations_tests::{column_names, open, table_exists};
use crate::identity::haex_migration_source;

/// The tables [`CHAT_RATCHET_0063`] creates; none of them is tracked by haex-crdt.
const DEVICE_TABLES: [&str; 5] = [
    "chat_ratchet_account_no_sync",
    "chat_ratchet_sessions_no_sync",
    "chat_ratchet_peers_no_sync",
    "chat_key_records_no_sync",
    "chat_outbox_sealed_no_sync",
];

fn assert_schema(db: &Database) {
    for table in DEVICE_TABLES {
        assert!(table_exists(db, table), "{table} exists");
        assert!(!has_hlc_column(db, table), "{table} stays on the device");
    }
    let outbox = column_names(db, "chat_outbox_no_sync");
    for column in ["awaiting", "accepted_at", "resends"] {
        assert!(
            outbox.iter().any(|name| name == column),
            "chat_outbox_no_sync.{column}"
        );
    }
    assert!(!has_hlc_column(db, "chat_outbox_no_sync"));
    let sessions = column_names(db, "chat_ratchet_sessions_no_sync");
    for column in [
        "installation_uuid",
        "session",
        "peer_identity_key",
        "renewed_at",
    ] {
        assert!(
            sessions.iter().any(|name| name == column),
            "chat_ratchet_sessions_no_sync.{column}"
        );
    }
}

#[tokio::test]
async fn migration_0063_gives_a_fresh_vault_the_ratchet_tables() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "ratchet-fresh", true, haex_migration_source());
        assert_schema(&db);
    })
    .await
    .expect("join");
}
