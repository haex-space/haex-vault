//! Row and answer types of the password manager (spec 034, data-model.md §Rust-Typen). They are
//! exported to the frontend with ts-rs (`src/types/bindings/`, `pnpm generate:ts-types`).
//!
//! Types that carry a secret ([`ItemInput`], [`ItemPatch`], [`KeyValueInput`], [`KeyValuePatch`],
//! [`RevealedSecret`]) implement `Debug` by hand and print `<redacted>` for the secret fields, so a
//! log line or an error built with `{:?}` can never carry a value (FR-040, rule Z10).

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::kind::EntryType;

mod history;
mod import_report;
mod inputs;
mod secrets;

pub use history::{
    HistorySecret, RestoreOutcome, SnapshotAttachmentView, SnapshotCodeView, SnapshotHeader,
    SnapshotKeyValueView, SnapshotPassView, SnapshotView,
};
pub use import_report::{AttentionKind, AttentionRow, ImportPreview, ImportReport};
pub use inputs::{GroupPatch, ItemInput, ItemPatch, KeyValueInput, KeyValuePatch};
use secrets::redacted;
pub use secrets::{
    CopyField, RevealedSecret, SecretField, SecretItem, SecretKeyValue, TextField, TotpCode,
};

/// A tag as the lists show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct TagRef {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
}

/// The view of an entry without secrets that lists deliver (FR-026). No password, TOTP secret,
/// passkey key, custom field, note or attachment ever appears here; only whether they exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct ItemHeader {
    pub id: String,
    pub title: Option<String>,
    pub username: Option<String>,
    pub url: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    /// `trash`, a folder id or `None` for the root.
    pub group_id: Option<String>,
    /// For an entry deleted directly: the folder it came from (the trash shows its path); `None`
    /// at the top level and for everything not deleted directly.
    pub trashed_from_group_id: Option<String>,
    pub tags: Vec<TagRef>,
    /// `YYYY-MM-DD`.
    pub expires_at: Option<String>,
    pub has_password: bool,
    pub has_totp: bool,
    pub passkey_count: u32,
    pub attachment_count: u32,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    /// The haex-vault function the entry belongs to (spec 038, rule Z14), `None` for the user's own; the
    /// window marks such entries.
    pub owner: Option<String>,
    /// `login`, `pass` or the text of a type of a newer build (spec 092, FR-001, FR-042).
    #[ts(type = "string")]
    pub kind: EntryType,
    /// Pass only: the kind of pass (`ticket`, `loyalty_card`, …) as stored; no code is in any of
    /// the fields below (FR-025).
    pub pass_kind: Option<String>,
    /// Pass only: a start that is a date alone, `YYYY-MM-DD`.
    pub start_date: Option<String>,
    /// Pass only: the start instant, UTC, RFC 3339 with milliseconds.
    pub start_at: Option<String>,
    /// Pass only: the zone of the place of `start_at`, an IANA name or a fixed offset.
    pub start_zone: Option<String>,
    /// Pass only: the entry this pass belongs to; may name an entry that has not arrived yet.
    pub parent_id: Option<String>,
    /// Pass only: the pass was read from a file (it carries the identity of that file); the view
    /// says so, because the entry is not a record the vault made itself (spec 092, FR-030).
    pub imported_from_file: bool,
}

/// Whether the stored TOTP secret can produce a code. A value that arrived through sync or an
/// import can be invalid (FR-003); the entry then shows a message instead of a code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub enum OtpState {
    None,
    Valid,
    Invalid,
}

/// A custom field in the detail view: its name and its stored value with the placeholders as they
/// are. Custom values show unmasked in the window (amends spec 034 FR-005); a placeholder's
/// resolved value still comes only through `passwords_reveal`.
#[derive(Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct KeyValueView {
    pub id: String,
    pub key: Option<String>,
    pub value: Option<String>,
    pub has_value: bool,
}

/// Prints no value: a custom field may hold a PIN (R7).
impl fmt::Debug for KeyValueView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyValueView")
            .field("id", &self.id)
            .field("key", &self.key)
            .field("value", &redacted(&self.value))
            .field("has_value", &self.has_value)
            .finish()
    }
}

/// An attachment of an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct AttachmentView {
    pub id: String,
    pub file_name: String,
    #[ts(type = "number")]
    pub size: u64,
    pub binary_hash: String,
}

/// A passkey of an entry without its keys (FR-004); spec 036 moved it to `model_passkeys.rs`.
pub use super::model_passkeys::PasskeyView;

/// The detail view of one entry, without secrets: `has_*` flags tell what exists, the values come
/// only through `reveal`, `copy_field` and `totp_code`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct ItemDetail {
    #[serde(flatten)]
    #[ts(flatten)]
    pub header: ItemHeader,
    pub note: Option<String>,
    /// JSON `{ "username": [..], … }`; the password manager only keeps it for the later bridge.
    pub autofill_aliases: Option<String>,
    pub otp_digits: Option<u32>,
    pub otp_period: Option<u32>,
    pub otp_algorithm: Option<String>,
    pub has_otp_secret: bool,
    pub otp_state: OtpState,
    pub key_values: Vec<KeyValueView>,
    pub attachments: Vec<AttachmentView>,
    pub passkeys: Vec<PasskeyView>,
    /// The placeholders in the reference fields (spec 036); filled by the service.
    pub references: super::model_references::ItemReferences,
}

/// What the built-in agent may see of an entry (FR-027): title, tag names, folder name and whether
/// a TOTP exists. No username, no URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct AgentHeader {
    pub id: String,
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub folder: Option<String>,
    pub has_totp: bool,
    /// `login`, `pass` or the text of a type of a newer build (spec 092, FR-027a).
    #[ts(type = "string")]
    pub kind: EntryType,
    /// Pass only, like the fields below; never a code.
    pub pass_kind: Option<String>,
    pub start_date: Option<String>,
    pub start_at: Option<String>,
    pub start_zone: Option<String>,
    /// `YYYY-MM-DD`; for a pass the end.
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct GroupRow {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub sort_order: Option<i32>,
    pub parent_id: Option<String>,
    pub trashed_from_parent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct TagRow {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub item_count: u32,
}

pub use crate::patch::Patch;

/// Everything the window needs for its store in one answer: every entry (also those in the trash,
/// the window separates them), every folder, every tag with its count. The user's overview only;
/// callers from outside get `list_headers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub headers: Vec<ItemHeader>,
    pub groups: Vec<GroupRow>,
    pub tags: Vec<TagRow>,
}

/// What a bulk action works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub enum TargetKind {
    Item,
    Group,
}

/// An entry or a folder, named by its id.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub kind: TargetKind,
    pub id: String,
}

/// A saved generator configuration (FR-014). Exactly one preset is the default; with two flagged
/// ones (concurrent writes on two devices) the list shows only the newest as the default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub length: u32,
    pub uppercase: bool,
    pub lowercase: bool,
    pub numbers: bool,
    pub symbols: bool,
    pub exclude_chars: String,
    pub use_pattern: bool,
    pub pattern: String,
    pub is_default: bool,
}

/// What the window sends to save a preset; an empty `id` creates one.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/", optional_fields)]
#[serde(rename_all = "camelCase", default)]
pub struct PresetInput {
    pub id: String,
    pub name: String,
    pub length: u32,
    pub uppercase: bool,
    pub lowercase: bool,
    pub numbers: bool,
    pub symbols: bool,
    pub exclude_chars: String,
    pub use_pattern: bool,
    pub pattern: String,
    pub is_default: bool,
}

impl Default for PresetInput {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            length: 16,
            uppercase: true,
            lowercase: true,
            numbers: true,
            symbols: true,
            exclude_chars: String::new(),
            use_pattern: false,
            pattern: String::new(),
            is_default: false,
        }
    }
}
