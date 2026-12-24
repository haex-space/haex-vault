//! haex-crdt 0.9 migration compatibility for the vault schema.

use std::collections::BTreeMap;

use haex_crdt::MigrationName;

/// haex-crdt 0.9 can resolve unique indexes only when they cover every row. SQLite treats NULL
/// values as distinct, so dropping the predicate preserves the idempotency key's existing rule.
pub const CHAT_IDEMPOTENCY_0083: &str = "DROP INDEX idx_chat_messages_idempotency_key;\n\
    --> statement-breakpoint\n\
    CREATE UNIQUE INDEX idx_chat_messages_idempotency_key ON chat_messages (idempotency_key);";

/// haex-crdt 0.9 requires non-null natural keys to use explicit merge indexes, not inline UNIQUE
/// constraints, because it cannot resolve the generated SQLite autoindexes. Rebuild all seven
/// tables converted by 0077; each row id remains derived from the same natural key and retains its
/// HLCs.
pub const NATURAL_KEY_MERGE_INDEXES_0084: &str = r#"CREATE TABLE preferences_new (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  key TEXT NOT NULL,
  value TEXT
);
--> statement-breakpoint
INSERT INTO preferences_new (id, vault_device_uuid, key, value, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync)
  SELECT id, vault_device_uuid, key, value, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync
  FROM preferences;
--> statement-breakpoint
DROP TABLE preferences;
--> statement-breakpoint
ALTER TABLE preferences_new RENAME TO preferences;
--> statement-breakpoint
CREATE INDEX idx_preferences_key ON preferences (key, vault_device_uuid);
--> statement-breakpoint
CREATE UNIQUE INDEX preferences_merge ON preferences (vault_device_uuid, key);
--> statement-breakpoint
CREATE TABLE vault_key_envelopes_new (
  id TEXT PRIMARY KEY NOT NULL,
  key_id BLOB NOT NULL,
  recipient BLOB NOT NULL,
  sender BLOB NOT NULL,
  envelope TEXT NOT NULL,
  device_list_hash BLOB NOT NULL,
  authorization BLOB NOT NULL
);
--> statement-breakpoint
INSERT INTO vault_key_envelopes_new (id, key_id, recipient, sender, envelope, device_list_hash, authorization, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync)
  SELECT id, key_id, recipient, sender, envelope, device_list_hash, authorization, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync
  FROM vault_key_envelopes;
--> statement-breakpoint
DROP TABLE vault_key_envelopes;
--> statement-breakpoint
ALTER TABLE vault_key_envelopes_new RENAME TO vault_key_envelopes;
--> statement-breakpoint
CREATE UNIQUE INDEX vault_key_envelopes_merge ON vault_key_envelopes (key_id, recipient);
--> statement-breakpoint
CREATE TABLE haex_passwords_pass_details_new (
  id TEXT PRIMARY KEY NOT NULL,
  item_id TEXT NOT NULL REFERENCES haex_passwords_item_details(id) ON DELETE CASCADE,
  pass_kind TEXT NOT NULL DEFAULT 'other',
  start_date TEXT,
  start_at TEXT,
  start_zone TEXT,
  parent_id TEXT,
  source_id TEXT
);
--> statement-breakpoint
INSERT INTO haex_passwords_pass_details_new (id, item_id, pass_kind, start_date, start_at, start_zone, parent_id, source_id, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync)
  SELECT id, item_id, pass_kind, start_date, start_at, start_zone, parent_id, source_id, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync
  FROM haex_passwords_pass_details;
--> statement-breakpoint
DROP TABLE haex_passwords_pass_details;
--> statement-breakpoint
ALTER TABLE haex_passwords_pass_details_new RENAME TO haex_passwords_pass_details;
--> statement-breakpoint
CREATE INDEX idx_haex_passwords_pass_details_parent_id ON haex_passwords_pass_details (parent_id);
--> statement-breakpoint
CREATE UNIQUE INDEX haex_passwords_pass_details_merge ON haex_passwords_pass_details (item_id);
--> statement-breakpoint
CREATE TABLE haex_passwords_group_items_new (
  id TEXT PRIMARY KEY NOT NULL,
  item_id TEXT NOT NULL REFERENCES haex_passwords_item_details(id) ON DELETE CASCADE,
  group_id TEXT REFERENCES haex_passwords_groups(id) ON DELETE CASCADE,
  trashed_from_group_id TEXT
);
--> statement-breakpoint
INSERT INTO haex_passwords_group_items_new (id, item_id, group_id, trashed_from_group_id, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync)
  SELECT id, item_id, group_id, trashed_from_group_id, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync
  FROM haex_passwords_group_items;
--> statement-breakpoint
DROP TABLE haex_passwords_group_items;
--> statement-breakpoint
ALTER TABLE haex_passwords_group_items_new RENAME TO haex_passwords_group_items;
--> statement-breakpoint
CREATE INDEX idx_pw_group_items_group ON haex_passwords_group_items (group_id);
--> statement-breakpoint
CREATE UNIQUE INDEX haex_passwords_group_items_merge ON haex_passwords_group_items (item_id);
--> statement-breakpoint
CREATE TABLE haex_contacts_phone_runs_new (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  state TEXT NOT NULL,
  paused_reason TEXT,
  last_run_at TEXT,
  counts TEXT
);
--> statement-breakpoint
INSERT INTO haex_contacts_phone_runs_new (id, vault_device_uuid, state, paused_reason, last_run_at, counts, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync)
  SELECT id, vault_device_uuid, state, paused_reason, last_run_at, counts, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync
  FROM haex_contacts_phone_runs;
--> statement-breakpoint
DROP TABLE haex_contacts_phone_runs;
--> statement-breakpoint
ALTER TABLE haex_contacts_phone_runs_new RENAME TO haex_contacts_phone_runs;
--> statement-breakpoint
CREATE UNIQUE INDEX haex_contacts_phone_runs_merge ON haex_contacts_phone_runs (vault_device_uuid);
--> statement-breakpoint
CREATE TABLE model_checks_new (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  model_id TEXT NOT NULL,
  check_name TEXT NOT NULL,
  verdict TEXT NOT NULL,
  matched_marker TEXT,
  duration_ms INTEGER NOT NULL CHECK (duration_ms >= 0),
  completion_tokens INTEGER CHECK (completion_tokens IS NULL OR completion_tokens >= 0),
  file_sha256 TEXT NOT NULL,
  suite_version INTEGER NOT NULL,
  support_version INTEGER NOT NULL,
  finished_at INTEGER NOT NULL
);
--> statement-breakpoint
INSERT INTO model_checks_new (id, vault_device_uuid, model_id, check_name, verdict, matched_marker, duration_ms, completion_tokens, file_sha256, suite_version, support_version, finished_at, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync)
  SELECT id, vault_device_uuid, model_id, check_name, verdict, matched_marker, duration_ms, completion_tokens, file_sha256, suite_version, support_version, finished_at, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync
  FROM model_checks;
--> statement-breakpoint
DROP TABLE model_checks;
--> statement-breakpoint
ALTER TABLE model_checks_new RENAME TO model_checks;
--> statement-breakpoint
CREATE UNIQUE INDEX model_checks_merge ON model_checks (vault_device_uuid, model_id, check_name);
--> statement-breakpoint
CREATE TABLE extension_kv_new (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  extension_id TEXT NOT NULL REFERENCES extensions(id) ON DELETE CASCADE,
  key TEXT NOT NULL,
  value TEXT NOT NULL
);
--> statement-breakpoint
INSERT INTO extension_kv_new (id, vault_device_uuid, extension_id, key, value, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync)
  SELECT id, vault_device_uuid, extension_id, key, value, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync
  FROM extension_kv;
--> statement-breakpoint
DROP TABLE extension_kv;
--> statement-breakpoint
ALTER TABLE extension_kv_new RENAME TO extension_kv;
--> statement-breakpoint
CREATE UNIQUE INDEX extension_kv_merge ON extension_kv (vault_device_uuid, extension_id, key);"#;

/// The original `known_devices` migration used inline `UNIQUE`, which creates a SQLite autoindex.
/// haex-crdt 0.9 cannot resolve that index, so rebuild it under an explicit merge-index name.
/// Migrations run with foreign keys disabled; references to `known_devices` keep their target name
/// and are checked when the migration transaction commits.
pub const KNOWN_DEVICES_MERGE_INDEX_0085: &str = r#"CREATE TABLE known_devices_new (
  installation_uuid TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL,
  alias TEXT,
  first_seen INTEGER NOT NULL
);
--> statement-breakpoint
INSERT INTO known_devices_new (installation_uuid, vault_device_uuid, alias, first_seen, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync)
  SELECT installation_uuid, vault_device_uuid, alias, first_seen, haex_hlc_no_sync, haex_column_hlcs_no_sync, haex_column_sigs_no_sync
  FROM known_devices;
--> statement-breakpoint
DROP TABLE known_devices;
--> statement-breakpoint
ALTER TABLE known_devices_new RENAME TO known_devices;
--> statement-breakpoint
CREATE UNIQUE INDEX known_devices_merge ON known_devices (vault_device_uuid);"#;

/// Registers all haex-crdt 0.9 compatibility migrations.
pub(super) fn register(migrations: &mut BTreeMap<MigrationName, String>) {
    migrations.insert(
        MigrationName::from("0083_chat_idempotency_index"),
        CHAT_IDEMPOTENCY_0083.to_owned(),
    );
    migrations.insert(
        MigrationName::from("0084_natural_key_merge_indexes"),
        NATURAL_KEY_MERGE_INDEXES_0084.to_owned(),
    );
    migrations.insert(
        MigrationName::from("0085_known_devices_merge_index"),
        KNOWN_DEVICES_MERGE_INDEX_0085.to_owned(),
    );
}
