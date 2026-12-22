//! Checks the haex-crdt 0.9 compatible indexes on `chat_messages` and `extension_kv`.

use super::migrations_tests::open;
use crate::identity::haex_migration_source;
use haex_crdt::rusqlite::params;

#[tokio::test]
async fn migration_0082_makes_the_chat_idempotency_index_non_partial() {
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
async fn migration_0083_replaces_the_extension_kv_autoindex_with_a_merge_index() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "extension-kv-merge-index",
            true,
            haex_migration_source(),
        );
        let (unique, origin): (i64, String) = db
            .with_connection(|conn| {
                Ok(conn.query_row(
                    "SELECT \"unique\", origin FROM pragma_index_list('extension_kv') \
                     WHERE name = ?1",
                    params!["extension_kv_merge"],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?)
            })
            .expect("read extension key merge index");
        let inline_uniques: i64 = db
            .with_connection(|conn| {
                Ok(conn.query_row(
                    "SELECT COUNT(*) FROM pragma_index_list('extension_kv') \
                     WHERE origin = 'u' AND \"unique\" = 1",
                    [],
                    |row| row.get(0),
                )?)
            })
            .expect("read extension key inline unique indexes");

        assert_eq!(unique, 1);
        assert_eq!(origin, "c");
        assert_eq!(inline_uniques, 0);
    })
    .await
    .expect("join");
}
