//! What an import could not bring over unchanged and what it would bring over, as the window shows it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What an import could not bring over unchanged (contracts/import-mapping.md §Bericht).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum AttentionKind {
    AttachmentTooLarge,
    AttachmentUnreadable,
    PasskeyKeyUnreadable,
    PasskeyPublicKeyMissing,
    PasskeyDuplicate,
    TotpInvalid,
    IconNotMapped,
    ValueNotStorable,
    SourceSetting,
    HistoryUnreadable,
    GroupReparented,
    TagMerged,
    UnknownSourceData,
}

/// One place where the user has to rework by hand: entry, folder path and what is missing; never a
/// value of a secret.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct AttentionRow {
    /// The entry the place belongs to, so the window can open it; `None` for the source as a whole.
    pub item_id: Option<String>,
    pub title: String,
    pub folder_path: String,
    pub kind: AttentionKind,
    pub field: Option<String>,
    pub file_name: Option<String>,
    pub size_mib: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub imported: u32,
    /// Folders created; one the vault already had is used and not counted.
    pub folders: u32,
    pub attachments: u32,
    pub passkeys: u32,
    pub trashed: u32,
    pub history_states: u32,
    pub skipped_duplicates: u32,
    /// KeePass references that became haex-vault placeholders (spec 036, FR-050).
    pub references_converted: u32,
    /// KeePass references that stayed text (no unique source, or a field haex-vault cannot point at).
    pub references_left_as_text: u32,
    pub needs_attention: Vec<AttentionRow>,
}

/// What an import would bring over, counted before anything is written (FR-023). `warnings` are
/// the kinds of [`AttentionKind`] that occur, as their snake_case names; the window gives each a
/// text. Never a value of a secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub entries: u32,
    pub groups: u32,
    pub trashed_entries: u32,
    pub history_states: u32,
    pub attachments: u32,
    pub passkeys: u32,
    pub duplicates: u32,
    pub tags: u32,
    pub presets: u32,
    pub warnings: Vec<String>,
}
