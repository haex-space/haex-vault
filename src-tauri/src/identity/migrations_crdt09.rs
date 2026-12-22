//! haex-crdt 0.9 migration compatibility for the vault schema.

/// haex-crdt 0.9 can resolve unique indexes only when they cover every row. SQLite treats NULL
/// values as distinct, so dropping the predicate preserves the idempotency key's existing rule.
pub const CHAT_IDEMPOTENCY_0082: &str = "DROP INDEX idx_chat_messages_idempotency_key;\n\
    --> statement-breakpoint\n\
    CREATE UNIQUE INDEX idx_chat_messages_idempotency_key ON chat_messages (idempotency_key);";
