//! The migrations of spec 125 (large files from the chat go as a file share).
//!
//! `chat_attachments` is tracked by haex-crdt, so its new columns raise
//! [`super::migrations::HAEX_TRIGGER_VERSION`]; the device-local table does not.

use std::collections::BTreeMap;

use haex_crdt::MigrationName;

/// A share card of a message is a row of `kind = 'share'`: the file share's id at the sender's vault
/// and the endpoint id (hex) of the device that serves it.
const CHAT_ATTACHMENT_SHARE_0082: &str = "\
ALTER TABLE chat_attachments ADD COLUMN share_id TEXT;
--> statement-breakpoint
ALTER TABLE chat_attachments ADD COLUMN share_device TEXT;";

/// Copies from another device that the closed vault interrupted (US4), one row per copy. A `_no_sync`
/// table: the partial data lies on this device. `vault_device_uuid` keeps a vault file copied to another
/// device from listing them there. `items` is JSON, `updated_at` Unix milliseconds; `place` to
/// `final_sha256` describe the file the copy was at.
const FILES_INTERRUPTED_0086: &str = "\
CREATE TABLE haex_files_interrupted_no_sync (
  id TEXT PRIMARY KEY NOT NULL,
  vault_device_uuid TEXT NOT NULL,
  source_id TEXT NOT NULL,
  target TEXT NOT NULL,
  items TEXT NOT NULL,
  items_done INTEGER NOT NULL,
  place TEXT,
  part TEXT,
  mark_etag TEXT,
  checkpoint INTEGER NOT NULL,
  part_sha256 TEXT,
  finalizing_path TEXT,
  final_size INTEGER,
  final_sha256 TEXT,
  updated_at INTEGER NOT NULL
);";

/// Adds the migrations of spec 125 to the vault's migration set `m`.
pub(super) fn register(m: &mut BTreeMap<MigrationName, String>) {
    m.insert(
        MigrationName::from("0082_chat_attachment_share"),
        CHAT_ATTACHMENT_SHARE_0082.to_owned(),
    );
    m.insert(
        MigrationName::from("0086_files_interrupted"),
        FILES_INTERRUPTED_0086.to_owned(),
    );
}
