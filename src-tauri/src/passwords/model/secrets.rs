//! Revealing secrets: which secret is asked for, the revealed secret with its redacted debug output, the copied fields, the TOTP code and the single-entry secret answer.

use serde::{Deserialize, Serialize};
use std::fmt;
use ts_rs::TS;
use zeroize::Zeroizing;

/// Which secret of an entry to reveal.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SecretField {
    Password,
    OtpSecret,
    KeyValue {
        id: String,
    },
    /// User name, address and note are no secrets, but with a placeholder their resolved value can
    /// hold one (spec 036, FR-045, FR-047), so it is revealed like a secret.
    Username,
    Url,
    Note,
    /// The stored password with its placeholders unresolved, for the editor, which shows the
    /// password in a plain field and must write placeholders back as they are.
    StoredPassword,
}

/// A secret on its way to the user's eyes: the one type that serialises a value to the webview.
/// Zeroed when dropped; `Debug` prints no value.
#[derive(Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct RevealedSecret {
    #[ts(type = "string")]
    pub value: Zeroizing<String>,
}

impl fmt::Debug for RevealedSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RevealedSecret(<redacted>)")
    }
}

/// `Some(<redacted>)` or `None`: whether a secret is present, never what it is.
pub(super) fn redacted(value: &Option<String>) -> Option<&'static str> {
    value.as_ref().map(|_| "<redacted>")
}

/// The field a text copied from the window comes from (`passwords_copy_text`): its placeholders
/// are resolved as in that field of the entry (spec 036, FR-045).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TextField {
    Username,
    Password,
    Url,
    Note,
    /// The custom field with this name.
    KeyValue {
        key: String,
    },
}

/// Which value `passwords_copy_field` puts on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CopyField {
    Username,
    Password,
    /// The current TOTP code, not the secret.
    Totp,
    KeyValue {
        id: String,
    },
    Url,
    Note,
}

/// The current TOTP code of an entry, computed in Rust (FR-003).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct TotpCode {
    pub code: String,
    pub remaining_seconds: u32,
    pub period: u32,
    pub digits: u32,
}

/// A custom field with its value, as the single-entry secret read delivers it.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretKeyValue {
    pub id: String,
    pub key: Option<String>,
    pub value: Option<String>,
}

/// The whole entry with its secrets, the answer of the single-entry read for callers from outside
/// (FR-026: only on a request for one entry that a grant covers). `Debug` prints no value.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretItem {
    pub id: String,
    pub title: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub note: Option<String>,
    pub url: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub expires_at: Option<String>,
    pub otp_secret: Option<String>,
    pub otp_digits: Option<u32>,
    pub otp_period: Option<u32>,
    pub otp_algorithm: Option<String>,
    /// The stored JSON text of the autofill aliases.
    pub autofill_aliases: Option<String>,
    /// All tag names of the entry (rule Z12).
    pub tags: Vec<String>,
    pub key_values: Vec<SecretKeyValue>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

impl fmt::Debug for SecretItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretItem")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("secrets", &"<redacted>")
            .finish_non_exhaustive()
    }
}
