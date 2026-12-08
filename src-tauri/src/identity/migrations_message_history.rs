//! SQL of migration `0075_message_history` (spec 117, data-model.md): the toasts this device showed
//! while the vault was unlocked, one row per toast.
//!
//! A `_no_sync` table: a toast is what this device showed, its text may hold vault content, and the
//! history stays on the device (FR-003). Every row carries `vault_device_uuid` and only this device's
//! rows are listed, so a vault file copied to another device shows nothing of the first one.
//! [`super::migrations::HAEX_TRIGGER_VERSION`] stays.

/// The migration `0075_message_history`; registered in [`super::migrations::haex_migration_source`].
///
/// `id` is the random id the recorder gives a toast at first sight (research R2); `first_at` and
/// `last_at` are Unix milliseconds; `repeats` counts the same toast within 10 s. The index serves the
/// listing and the pruning of one device, newest first.
pub const MESSAGE_HISTORY_0075: &str = r#"CREATE TABLE haex_message_history_no_sync (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL,
  kind TEXT NOT NULL,
  title TEXT NOT NULL,
  description TEXT,
  origin TEXT NOT NULL,
  first_at INTEGER NOT NULL,
  last_at INTEGER NOT NULL,
  repeats INTEGER NOT NULL
);
--> statement-breakpoint
CREATE INDEX haex_message_history_no_sync_device_last_at ON haex_message_history_no_sync (vault_device_uuid, last_at);"#;
