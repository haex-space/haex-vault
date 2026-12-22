//! haex-crdt 0.9 migration compatibility for the vault schema.

/// haex-crdt 0.9 can resolve unique indexes only when they cover every row. SQLite treats NULL
/// values as distinct, so dropping the predicate preserves the idempotency key's existing rule.
pub const CHAT_IDEMPOTENCY_0082: &str = "DROP INDEX idx_chat_messages_idempotency_key;\n\
    --> statement-breakpoint\n\
    CREATE UNIQUE INDEX idx_chat_messages_idempotency_key ON chat_messages (idempotency_key);";

/// haex-crdt 0.9 requires non-null natural keys to use explicit merge indexes, not inline UNIQUE
/// constraints, because it cannot resolve the generated SQLite autoindexes.
pub const NATURAL_KEY_MERGE_INDEXES_0083: &str = r#"CREATE TABLE haex_contacts_phone_runs_new (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  state TEXT NOT NULL,
  paused_reason TEXT,
  last_run_at TEXT,
  counts TEXT
);
--> statement-breakpoint
INSERT INTO haex_contacts_phone_runs_new (id, vault_device_uuid, state, paused_reason, last_run_at, counts, haex_hlc_no_sync, haex_column_hlcs_no_sync)
  SELECT id, vault_device_uuid, state, paused_reason, last_run_at, counts, haex_hlc_no_sync, haex_column_hlcs_no_sync
  FROM haex_contacts_phone_runs;
--> statement-breakpoint
DROP TABLE haex_contacts_phone_runs;
--> statement-breakpoint
ALTER TABLE haex_contacts_phone_runs_new RENAME TO haex_contacts_phone_runs;
--> statement-breakpoint
CREATE UNIQUE INDEX haex_contacts_phone_runs_merge ON haex_contacts_phone_runs (vault_device_uuid);
--> statement-breakpoint
CREATE TABLE extension_kv_new (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  extension_id TEXT NOT NULL REFERENCES extensions(id) ON DELETE CASCADE,
  key TEXT NOT NULL,
  value TEXT NOT NULL
);
--> statement-breakpoint
INSERT INTO extension_kv_new (id, vault_device_uuid, extension_id, key, value, haex_hlc_no_sync, haex_column_hlcs_no_sync)
  SELECT id, vault_device_uuid, extension_id, key, value, haex_hlc_no_sync, haex_column_hlcs_no_sync
  FROM extension_kv;
--> statement-breakpoint
DROP TABLE extension_kv;
--> statement-breakpoint
ALTER TABLE extension_kv_new RENAME TO extension_kv;
--> statement-breakpoint
CREATE UNIQUE INDEX extension_kv_merge ON extension_kv (vault_device_uuid, extension_id, key);"#;
