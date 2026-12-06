//! SQL of migration `0074_model_checks` (spec 113, data-model.md): what the checks of a local
//! model's output format found, one row per device, model and check.
//!
//! The table belongs to a device (ADR 0001): the output format and the speed are what this device's
//! engine and file produced, so every row carries `vault_device_uuid` and is only ever read for the
//! current device. A row that arrives from another device, or in a copied vault file, is no result
//! here. It has no UNIQUE constraint besides its primary key (a conflict would halt the sync).
//!
//! A new CRDT table raises [`super::migrations::HAEX_TRIGGER_VERSION`].

/// The migration `0074_model_checks`; registered in [`super::migrations::haex_migration_source`].
///
/// A check that did not finish has no row (the `status` list leaves it out on purpose), and a
/// failure kind belongs to a failed row only. The text holds no conversation and no model answer:
/// `matched_marker` is a fixed string a format declares.
pub const MODEL_CHECKS_0074: &str = r#"CREATE TABLE model_checks (
  vault_device_uuid TEXT NOT NULL REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  model_id TEXT NOT NULL,
  check_name TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('passed', 'failed', 'skipped', 'error')),
  failure_kind TEXT,
  matched_marker TEXT,
  duration_ms INTEGER NOT NULL CHECK (duration_ms >= 0),
  completion_tokens INTEGER CHECK (completion_tokens IS NULL OR completion_tokens >= 0),
  file_sha256 TEXT NOT NULL,
  suite_version INTEGER NOT NULL,
  support_version INTEGER NOT NULL,
  finished_at INTEGER NOT NULL,
  PRIMARY KEY (vault_device_uuid, model_id, check_name),
  CHECK ((status = 'failed') = (failure_kind IS NOT NULL))
);"#;
