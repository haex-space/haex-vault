//! The migrations of spec 125 (large files from the chat go as a file share).
//!
//! `chat_attachments` is tracked by haex-crdt, so its new columns raise
//! [`super::migrations::HAEX_TRIGGER_VERSION`].

use std::collections::BTreeMap;

use haex_crdt::MigrationName;

/// A share card of a message is a row of `kind = 'share'`: the file share's id at the sender's vault
/// and the endpoint id (hex) of the device that serves it.
const CHAT_ATTACHMENT_SHARE_0082: &str = "\
ALTER TABLE chat_attachments ADD COLUMN share_id TEXT;
--> statement-breakpoint
ALTER TABLE chat_attachments ADD COLUMN share_device TEXT;";

/// Adds the migrations of spec 125 to the vault's migration set `m`.
pub(super) fn register(m: &mut BTreeMap<MigrationName, String>) {
    m.insert(
        MigrationName::from("0082_chat_attachment_share"),
        CHAT_ATTACHMENT_SHARE_0082.to_owned(),
    );
}
