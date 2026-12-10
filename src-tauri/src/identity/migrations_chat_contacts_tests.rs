//! Migration test for `0049_chat_contacts` (spec 072, data-model.md): a fresh vault ends with the
//! new tables and `chat_threads` columns; synced tables are tracked by haex-crdt without a UNIQUE
//! constraint, device tables are not tracked.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `sqlite_master` and `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use haex_crdt::Database;

use super::migrations_extensions_tests::{has_hlc_column, unique_indexes};
use super::migrations_tests::{column_names, open, table_exists};
use crate::identity::haex_migration_source;

/// The columns 0049 adds to the existing `chat_threads`.
const THREAD_COLUMNS: [&str; 8] = [
    "kind",
    "state",
    "peer_vault",
    "muted",
    "last_read_at",
    "picture",
    "meta_at",
    "meta_op",
];

/// The device-local tables of [`CHAT_CONTACTS_0049`].
const DEVICE_TABLES: [&str; 6] = [
    "chat_outbox_no_sync",
    "chat_wraps_seen_no_sync",
    "chat_relay_cursors_no_sync",
    "chat_blobs_no_sync",
    "chat_attachment_files_no_sync",
    "chat_group_parts_no_sync",
];

/// The tables of [`CHAT_CONTACTS_0049`] that haex-crdt tracks and syncs.
const SYNCED_TABLES: [&str; 4] = [
    "chat_members",
    "chat_peer_messages",
    "chat_attachments",
    "chat_deliveries",
];

fn assert_schema(db: &Database) {
    for table in SYNCED_TABLES {
        assert!(table_exists(db, table), "{table} exists");
        assert!(has_hlc_column(db, table), "{table} is tracked by haex-crdt");
        assert_eq!(
            unique_indexes(db, table),
            0,
            "{table}: a UNIQUE constraint would halt the sync"
        );
    }
    for table in DEVICE_TABLES {
        assert!(table_exists(db, table), "{table} exists");
        assert!(!has_hlc_column(db, table), "{table} stays on the device");
    }
    let columns = column_names(db, "chat_threads");
    for column in THREAD_COLUMNS {
        assert!(
            columns.iter().any(|name| name == column),
            "chat_threads.{column}"
        );
    }
}

#[tokio::test]
async fn migration_0049_gives_a_fresh_vault_the_chat_tables() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "chat-fresh", true, haex_migration_source());
        assert_schema(&db);
    })
    .await
    .expect("join");
}
