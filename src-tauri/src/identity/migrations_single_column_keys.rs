//! SQL of migration `0076_single_column_keys` (spec 118, research R3, data-model.md).
//!
//! haex-crdt 0.6 opens a vault only when every synced table is keyed by one `NOT NULL` column that
//! is no foreign key. Seven tables were keyed by their natural key. Each is rebuilt with a new
//! first column `id`, the derived key of `crate::sync::row_ids` computed with haex-crdt's
//! `crdt_derived_id` under haex-vault's namespace, the table name first. The old key columns stay
//! `NOT NULL` and become `UNIQUE` together; their foreign keys stay on the columns.
//!
//! Rows keep their HLCs, so last-writer-wins is unchanged and every device gives a row the same id.
//! Signatures are not copied: they cover the old row key. haex-crdt signs the rebuilt tables on
//! the open that ran this migration and gives the former key columns their row's HLC, so they ship
//! (haex-crdt spec 005). Dropping a table writes no delete markers.
//!
//! A table rebuilt here changes its tracked columns, so it raises
//! [`super::migrations::HAEX_TRIGGER_VERSION`]. The namespace below is
//! [`crate::sync::row_ids::ROW_ID_NAMESPACE`], spelled out because a migration is frozen.

/// The migration `0076_single_column_keys`; registered in [`super::migrations::haex_migration_source`].
pub const SINGLE_COLUMN_KEYS_0076: &str = r#"CREATE TABLE preferences_new (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  key TEXT NOT NULL,
  value TEXT,
  UNIQUE (vault_device_uuid, key)
);
--> statement-breakpoint
INSERT INTO preferences_new (id, vault_device_uuid, key, value, haex_hlc_no_sync, haex_column_hlcs_no_sync)
  SELECT crdt_derived_id('90727367-40e3-467e-aa64-f725b58307c8', 'preferences', vault_device_uuid, key),
         vault_device_uuid, key, value, haex_hlc_no_sync, haex_column_hlcs_no_sync
  FROM preferences;
--> statement-breakpoint
DROP TABLE preferences;
--> statement-breakpoint
ALTER TABLE preferences_new RENAME TO preferences;
--> statement-breakpoint
CREATE INDEX idx_preferences_key ON preferences (key, vault_device_uuid);
--> statement-breakpoint
CREATE TABLE vault_key_envelopes_new (
  id TEXT PRIMARY KEY NOT NULL,
  key_id BLOB NOT NULL,
  recipient BLOB NOT NULL,
  sender BLOB NOT NULL,
  envelope TEXT NOT NULL,
  device_list_hash BLOB NOT NULL,
  authorization BLOB NOT NULL,
  UNIQUE (key_id, recipient)
);
--> statement-breakpoint
INSERT INTO vault_key_envelopes_new (id, key_id, recipient, sender, envelope, device_list_hash, authorization, haex_hlc_no_sync, haex_column_hlcs_no_sync)
  SELECT crdt_derived_id('90727367-40e3-467e-aa64-f725b58307c8', 'vault_key_envelopes', key_id, recipient),
         key_id, recipient, sender, envelope, device_list_hash, authorization, haex_hlc_no_sync, haex_column_hlcs_no_sync
  FROM vault_key_envelopes;
--> statement-breakpoint
DROP TABLE vault_key_envelopes;
--> statement-breakpoint
ALTER TABLE vault_key_envelopes_new RENAME TO vault_key_envelopes;
--> statement-breakpoint
CREATE TABLE haex_passwords_pass_details_new (
  id TEXT PRIMARY KEY NOT NULL,
  item_id TEXT NOT NULL UNIQUE REFERENCES haex_passwords_item_details(id) ON DELETE CASCADE,
  pass_kind TEXT NOT NULL DEFAULT 'other',
  start_date TEXT,
  start_at TEXT,
  start_zone TEXT,
  parent_id TEXT,
  source_id TEXT
);
--> statement-breakpoint
INSERT INTO haex_passwords_pass_details_new (id, item_id, pass_kind, start_date, start_at, start_zone, parent_id, source_id, haex_hlc_no_sync, haex_column_hlcs_no_sync)
  SELECT crdt_derived_id('90727367-40e3-467e-aa64-f725b58307c8', 'haex_passwords_pass_details', item_id),
         item_id, pass_kind, start_date, start_at, start_zone, parent_id, source_id, haex_hlc_no_sync, haex_column_hlcs_no_sync
  FROM haex_passwords_pass_details;
--> statement-breakpoint
DROP TABLE haex_passwords_pass_details;
--> statement-breakpoint
ALTER TABLE haex_passwords_pass_details_new RENAME TO haex_passwords_pass_details;
--> statement-breakpoint
CREATE INDEX idx_haex_passwords_pass_details_parent_id ON haex_passwords_pass_details (parent_id);
--> statement-breakpoint
CREATE TABLE haex_passwords_group_items_new (
  id TEXT PRIMARY KEY NOT NULL,
  item_id TEXT NOT NULL UNIQUE REFERENCES haex_passwords_item_details(id) ON DELETE CASCADE,
  group_id TEXT REFERENCES haex_passwords_groups(id) ON DELETE CASCADE,
  trashed_from_group_id TEXT
);
--> statement-breakpoint
INSERT INTO haex_passwords_group_items_new (id, item_id, group_id, trashed_from_group_id, haex_hlc_no_sync, haex_column_hlcs_no_sync)
  SELECT crdt_derived_id('90727367-40e3-467e-aa64-f725b58307c8', 'haex_passwords_group_items', item_id),
         item_id, group_id, trashed_from_group_id, haex_hlc_no_sync, haex_column_hlcs_no_sync
  FROM haex_passwords_group_items;
--> statement-breakpoint
DROP TABLE haex_passwords_group_items;
--> statement-breakpoint
ALTER TABLE haex_passwords_group_items_new RENAME TO haex_passwords_group_items;
--> statement-breakpoint
CREATE INDEX idx_pw_group_items_group ON haex_passwords_group_items (group_id);
--> statement-breakpoint
CREATE TABLE haex_contacts_phone_runs_new (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL UNIQUE
    REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  state TEXT NOT NULL,
  paused_reason TEXT,
  last_run_at TEXT,
  counts TEXT
);
--> statement-breakpoint
INSERT INTO haex_contacts_phone_runs_new (id, vault_device_uuid, state, paused_reason, last_run_at, counts, haex_hlc_no_sync, haex_column_hlcs_no_sync)
  SELECT crdt_derived_id('90727367-40e3-467e-aa64-f725b58307c8', 'haex_contacts_phone_runs', vault_device_uuid),
         vault_device_uuid, state, paused_reason, last_run_at, counts, haex_hlc_no_sync, haex_column_hlcs_no_sync
  FROM haex_contacts_phone_runs;
--> statement-breakpoint
DROP TABLE haex_contacts_phone_runs;
--> statement-breakpoint
ALTER TABLE haex_contacts_phone_runs_new RENAME TO haex_contacts_phone_runs;
--> statement-breakpoint
CREATE TABLE extension_kv_new (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  extension_id TEXT NOT NULL REFERENCES extensions(id) ON DELETE CASCADE,
  key TEXT NOT NULL,
  value TEXT NOT NULL,
  UNIQUE (vault_device_uuid, extension_id, key)
);
--> statement-breakpoint
INSERT INTO extension_kv_new (id, vault_device_uuid, extension_id, key, value, haex_hlc_no_sync, haex_column_hlcs_no_sync)
  SELECT crdt_derived_id('90727367-40e3-467e-aa64-f725b58307c8', 'extension_kv', vault_device_uuid, extension_id, key),
         vault_device_uuid, extension_id, key, value, haex_hlc_no_sync, haex_column_hlcs_no_sync
  FROM extension_kv;
--> statement-breakpoint
DROP TABLE extension_kv;
--> statement-breakpoint
ALTER TABLE extension_kv_new RENAME TO extension_kv;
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
  finished_at INTEGER NOT NULL,
  UNIQUE (vault_device_uuid, model_id, check_name)
);
--> statement-breakpoint
INSERT INTO model_checks_new (id, vault_device_uuid, model_id, check_name, verdict, matched_marker, duration_ms, completion_tokens, file_sha256, suite_version, support_version, finished_at, haex_hlc_no_sync, haex_column_hlcs_no_sync)
  SELECT crdt_derived_id('90727367-40e3-467e-aa64-f725b58307c8', 'model_checks', vault_device_uuid, model_id, check_name),
         vault_device_uuid, model_id, check_name, verdict, matched_marker, duration_ms, completion_tokens, file_sha256, suite_version, support_version, finished_at, haex_hlc_no_sync, haex_column_hlcs_no_sync
  FROM model_checks;
--> statement-breakpoint
DROP TABLE model_checks;
--> statement-breakpoint
ALTER TABLE model_checks_new RENAME TO model_checks;"#;
