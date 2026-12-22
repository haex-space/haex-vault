//! Checks the haex-crdt 0.9 compatible index on `chat_messages`.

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
