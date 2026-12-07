//! The history states of an entry in the masked view, which secret of a state to reveal and what a restore did.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One state in the history of an entry, with the names of the fields that changed against the
/// state before it (values of secret fields only through `history_reveal`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct SnapshotHeader {
    pub id: String,
    pub item_id: String,
    pub modified_at: Option<String>,
    pub changed_fields: Vec<String>,
    pub attachment_count: u32,
}

/// A key-value of a history state in the masked view: the name, whether it has a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct SnapshotKeyValueView {
    pub key: Option<String>,
    pub has_value: bool,
}

/// An attachment of a history state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct SnapshotAttachmentView {
    pub file_name: String,
    pub binary_hash: String,
    /// Whether the binary data is still there (a restore skips the attachment if it is not).
    pub available: bool,
}

/// One history state of an entry without its secrets (FR-017): flags instead of the password, the
/// TOTP secret and the values of custom fields; the values come only through `history_reveal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct SnapshotView {
    pub id: String,
    pub item_id: String,
    pub modified_at: Option<String>,
    pub title: Option<String>,
    pub username: Option<String>,
    pub url: Option<String>,
    pub note: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub expires_at: Option<String>,
    pub has_password: bool,
    pub has_otp_secret: bool,
    pub otp_digits: Option<u32>,
    pub otp_period: Option<u32>,
    pub otp_algorithm: Option<String>,
    pub tags: Vec<String>,
    pub key_values: Vec<SnapshotKeyValueView>,
    pub attachments: Vec<SnapshotAttachmentView>,
    /// A state of a pass: its kind, start and the formats and labels of its codes (spec 092); never
    /// a value, `reveal` hands out one on request.
    pub pass: Option<SnapshotPassView>,
}

/// The pass block of a history state without any code value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct SnapshotPassView {
    pub pass_kind: Option<String>,
    pub start_date: Option<String>,
    pub start_at: Option<String>,
    pub start_zone: Option<String>,
    pub codes: Vec<SnapshotCodeView>,
}

/// A code of a history state: its format and label, in the order it had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct SnapshotCodeView {
    pub format: String,
    pub label: Option<String>,
    #[ts(type = "number")]
    pub position: i64,
}

/// Which secret of a history state to reveal.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HistorySecret {
    Password,
    OtpSecret,
    /// The custom field with this name (history states have no ids for them).
    KeyValue {
        key: String,
    },
    /// The code at this index of the state's list of codes (a pass, spec 092).
    Code {
        index: u32,
    },
}

/// What a restore of a history state did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct RestoreOutcome {
    pub updated_at: String,
    /// File names of attachments whose binary data is gone and that were therefore not re-linked.
    pub skipped_attachments: Vec<String>,
}
