//! What the window sends to create or change entries and folders: custom field inputs, item input and patches, and the folder patch.

use super::redacted;
use crate::patch::Patch;
use serde::Deserialize;
use std::fmt;
use ts_rs::TS;

/// A custom field to create.
#[derive(Clone, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/", optional_fields)]
#[serde(rename_all = "camelCase")]
pub struct KeyValueInput {
    pub key: String,
    pub value: Option<String>,
}

impl fmt::Debug for KeyValueInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyValueInput")
            .field("key", &self.key)
            .field("value", &redacted(&self.value))
            .finish()
    }
}

/// The data to create an entry with. Everything may be empty, also the title (FR-001).
#[derive(Clone, Default, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/", optional_fields)]
#[serde(rename_all = "camelCase", default)]
pub struct ItemInput {
    pub title: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub note: Option<String>,
    pub url: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub expires_at: Option<String>,
    /// A secret or an `otpauth://` address; normalised and checked on create (FR-003).
    pub otp_secret: Option<String>,
    pub otp_digits: Option<u32>,
    pub otp_period: Option<u32>,
    pub otp_algorithm: Option<String>,
    pub autofill_aliases: Option<String>,
    pub tags: Vec<String>,
    pub key_values: Vec<KeyValueInput>,
}

impl fmt::Debug for ItemInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ItemInput")
            .field("title", &self.title)
            .field("username", &self.username)
            .field("password", &redacted(&self.password))
            .field("url", &self.url)
            .field("otp_secret", &redacted(&self.otp_secret))
            .field("tags", &self.tags)
            .field("key_values", &self.key_values)
            .finish_non_exhaustive()
    }
}

/// A custom field in a partial update: `id` names an existing field, a missing `value` keeps its
/// stored value, a row with an empty key is dropped.
#[derive(Clone, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/", optional_fields)]
#[serde(rename_all = "camelCase")]
pub struct KeyValuePatch {
    pub id: Option<String>,
    pub key: String,
    pub value: Option<String>,
}

impl fmt::Debug for KeyValuePatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyValuePatch")
            .field("id", &self.id)
            .field("key", &self.key)
            .field("value", &redacted(&self.value))
            .finish()
    }
}

/// A partial update of an entry. A field that is absent stays as it is.
#[derive(Clone, Default, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase", default)]
pub struct ItemPatch {
    #[ts(type = "string | null", optional)]
    pub title: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub username: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub password: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub note: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub url: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub icon: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub color: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub expires_at: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub otp_secret: Patch<String>,
    #[ts(type = "number | null", optional)]
    pub otp_digits: Patch<u32>,
    #[ts(type = "number | null", optional)]
    pub otp_period: Patch<u32>,
    #[ts(type = "string | null", optional)]
    pub otp_algorithm: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub autofill_aliases: Patch<String>,
    /// Tag names; replaces the set when present.
    #[ts(optional)]
    pub tags: Option<Vec<String>>,
    /// Replaces the custom fields when present.
    #[ts(optional)]
    pub key_values: Option<Vec<KeyValuePatch>>,
}

impl fmt::Debug for ItemPatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ItemPatch")
            .field("title", &self.title)
            .field("username", &self.username)
            .field("password", &self.password)
            .field("otp_secret", &self.otp_secret)
            .field("tags", &self.tags)
            .field("key_values", &self.key_values)
            .finish_non_exhaustive()
    }
}

/// A partial update of a folder: a field that is absent stays as it is, `null` clears it.
#[derive(Clone, Debug, Default, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase", default)]
pub struct GroupPatch {
    #[ts(type = "string | null", optional)]
    pub name: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub description: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub icon: Patch<String>,
    #[ts(type = "string | null", optional)]
    pub color: Patch<String>,
    #[ts(type = "number | null", optional)]
    pub sort_order: Patch<i32>,
}
