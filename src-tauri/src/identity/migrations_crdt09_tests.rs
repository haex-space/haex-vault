//! Checks the haex-crdt 0.9 compatible indexes on `chat_messages` and natural-key tables.

// These tests read `pragma_index_list` and the rebuilt tables directly, which the CRDT write path
// does not expose.
#![allow(clippy::disallowed_methods)]

use super::migrations_tests::open;
use crate::identity::haex_migration_source;
use haex_crdt::rusqlite::params;

#[tokio::test]
async fn migration_0083_makes_the_chat_idempotency_index_non_partial() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "chat-idempotency-index",
            true,
            haex_migration_source(),
        );
        let (unique, partial): (i64, i64) = db
            .with_connection(|conn| {
                Ok(conn.query_row(
                    "SELECT \"unique\", partial FROM pragma_index_list('chat_messages') \
                     WHERE name = ?1",
                    params!["idx_chat_messages_idempotency_key"],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?)
            })
            .expect("read chat idempotency index");

        assert_eq!(unique, 1);
        assert_eq!(partial, 0);
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn migration_0084_replaces_inline_natural_keys_with_merge_indexes() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "natural-key-merge-indexes",
            true,
            haex_migration_source(),
        );
        for (table, index) in [
            ("preferences", "preferences_merge"),
            ("vault_key_envelopes", "vault_key_envelopes_merge"),
            (
                "haex_passwords_pass_details",
                "haex_passwords_pass_details_merge",
            ),
            (
                "haex_passwords_group_items",
                "haex_passwords_group_items_merge",
            ),
            ("model_checks", "model_checks_merge"),
            ("extension_kv", "extension_kv_merge"),
            ("haex_contacts_phone_runs", "haex_contacts_phone_runs_merge"),
        ] {
            let (unique, origin): (i64, String) = db
                .with_connection(|conn| {
                    Ok(conn.query_row(
                        "SELECT \"unique\", origin FROM pragma_index_list(?1) WHERE name = ?2",
                        params![table, index],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )?)
                })
                .expect("read natural key merge index");
            let inline_uniques: i64 = db
                .with_connection(|conn| {
                    Ok(conn.query_row(
                        "SELECT COUNT(*) FROM pragma_index_list(?1) \
                         WHERE origin = 'u' AND \"unique\" = 1",
                        params![table],
                        |row| row.get(0),
                    )?)
                })
                .expect("read natural key inline unique indexes");

            assert_eq!(unique, 1, "{table}");
            assert_eq!(origin, "c", "{table}");
            assert_eq!(inline_uniques, 0, "{table}");
        }
    })
    .await
    .expect("join");
}
