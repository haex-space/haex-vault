//! The shapes the SDK speaks: its entry input and the summary and full views, with the diff of an input against the stored entry.

use super::invalid;
use crate::extensions::error::BridgeError;
use crate::passwords::model::{
    ItemHeader, ItemInput, ItemPatch, KeyValueInput, KeyValuePatch, Patch, SecretItem,
    SecretKeyValue,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The SDK's `PasswordInput`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct SdkInput {
    pub(super) title: Option<String>,
    pub(super) username: Option<String>,
    pub(super) password: Option<String>,
    pub(super) note: Option<String>,
    pub(super) icon: Option<String>,
    pub(super) color: Option<String>,
    pub(super) url: Option<String>,
    pub(super) otp_secret: Option<String>,
    pub(super) otp_digits: Option<u32>,
    pub(super) otp_period: Option<u32>,
    pub(super) otp_algorithm: Option<String>,
    pub(super) autofill_aliases: Option<Aliases>,
    pub(super) expires_at: Option<String>,
    pub(super) tags: Vec<String>,
    pub(super) key_values: Option<Vec<SdkKeyValue>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct SdkKeyValue {
    pub(super) key: Option<String>,
    pub(super) value: Option<String>,
}

pub(super) fn input_of(params: &Value) -> Result<SdkInput, BridgeError> {
    let input = params
        .get("input")
        .filter(|i| i.is_object())
        .ok_or_else(|| invalid("input must be an object"))?;
    serde_json::from_value(input.clone()).map_err(|_| invalid("input not understood"))
}

pub(super) fn item_id(params: &Value) -> Result<String, BridgeError> {
    params
        .get("itemId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| invalid("itemId must be a string"))
}

/// The autofill aliases; ordered, so the stored text does not change with the order of a map.
pub(super) type Aliases = BTreeMap<String, Vec<String>>;

pub(super) fn aliases_text(aliases: Option<Aliases>) -> Option<String> {
    aliases.and_then(|a| serde_json::to_string(&a).ok())
}

/// The stored aliases as the SDK's map; a text of another shape reads as none.
pub(super) fn aliases_of(text: Option<&str>) -> Option<Aliases> {
    text.and_then(|text| serde_json::from_str(text).ok())
}

/// A field of the whole entry the SDK sends, against what the extension read: the same value is
/// `Keep`, so a placeholder stays a placeholder and a field the extension could not see stays as
/// it is (spec 036, FR-047); anything else is set or, when left out, cleared.
pub(super) fn against<T: PartialEq>(sent: Option<T>, seen: &Option<T>) -> Patch<T> {
    if sent == *seen {
        Patch::Keep
    } else {
        sent.map_or(Patch::Clear, Patch::Set)
    }
}

impl SdkInput {
    pub(super) fn into_create(self) -> ItemInput {
        ItemInput {
            title: self.title,
            username: self.username,
            password: self.password,
            note: self.note,
            url: self.url,
            icon: self.icon,
            color: self.color,
            expires_at: self.expires_at,
            otp_secret: self.otp_secret,
            otp_digits: self.otp_digits,
            otp_period: self.otp_period,
            otp_algorithm: self.otp_algorithm,
            autofill_aliases: aliases_text(self.autofill_aliases),
            tags: self.tags,
            key_values: self
                .key_values
                .unwrap_or_default()
                .into_iter()
                .map(|kv| KeyValueInput {
                    key: kv.key.unwrap_or_default(),
                    value: kv.value,
                })
                .collect(),
        }
    }

    /// The SDK sends the whole entry, so the patch is its difference to `seen`, the entry as the
    /// extension read it: a field left out is cleared, the tags and custom fields are replaced.
    pub(super) fn into_patch(self, seen: &SecretItem) -> ItemPatch {
        fn otp<T>(same: bool, sent: Option<T>) -> Patch<T> {
            if same {
                Patch::Keep
            } else {
                sent.map_or(Patch::Clear, Patch::Set)
            }
        }
        // The TOTP parts go together: a new secret without its parts would reset them.
        let otp_same = self.otp_secret == seen.otp_secret
            && self.otp_digits == seen.otp_digits
            && self.otp_period == seen.otp_period
            && self.otp_algorithm == seen.otp_algorithm;
        ItemPatch {
            title: against(self.title, &seen.title),
            username: against(self.username, &seen.username),
            password: against(self.password, &seen.password),
            note: against(self.note, &seen.note),
            url: against(self.url, &seen.url),
            icon: against(self.icon, &seen.icon),
            color: against(self.color, &seen.color),
            expires_at: against(self.expires_at, &seen.expires_at),
            otp_secret: otp(otp_same, self.otp_secret),
            otp_digits: otp(otp_same, self.otp_digits),
            otp_period: otp(otp_same, self.otp_period),
            otp_algorithm: otp(otp_same, self.otp_algorithm),
            autofill_aliases: against(
                aliases_text(self.autofill_aliases),
                &aliases_text(aliases_of(seen.autofill_aliases.as_deref())),
            ),
            tags: (self.tags != seen.tags).then_some(self.tags),
            key_values: key_values_against(self.key_values.unwrap_or_default(), &seen.key_values),
        }
    }
}

/// The custom fields the SDK sends, against those the extension read. They carry no id, so a sent
/// field takes the row of the first unclaimed read field with its key: an unchanged value keeps
/// the stored one (a placeholder stays), the row keeps its id. `None` when nothing changed; the
/// service keeps the fields the extension cannot see.
pub(super) fn key_values_against(
    sent: Vec<SdkKeyValue>,
    seen: &[SecretKeyValue],
) -> Option<Vec<KeyValuePatch>> {
    let unchanged = sent.len() == seen.len()
        && sent
            .iter()
            .zip(seen)
            .all(|(s, r)| s.key == r.key && s.value == r.value);
    if unchanged {
        return None;
    }
    let mut unclaimed: Vec<&SecretKeyValue> = seen.iter().collect();
    Some(
        sent.into_iter()
            .map(|kv| {
                let read = unclaimed
                    .iter()
                    .position(|r| r.key == kv.key)
                    .map(|at| unclaimed.remove(at));
                let key = kv.key.unwrap_or_default();
                match read {
                    Some(read) => KeyValuePatch {
                        id: Some(read.id.clone()),
                        key,
                        value: (kv.value != read.value).then(|| kv.value.unwrap_or_default()),
                    },
                    None => KeyValuePatch {
                        id: None,
                        key,
                        value: kv.value,
                    },
                }
            })
            .collect(),
    )
}

/// The SDK's `PasswordItemSummary`.
pub(super) fn summary(header: ItemHeader) -> Value {
    json!({
        "id": header.id,
        "title": header.title,
        "username": header.username,
        "url": header.url,
        "icon": header.icon,
        "color": header.color,
        "tags": header.tags.into_iter().map(|t| t.name).collect::<Vec<_>>(),
        "createdAt": header.created_at,
        "updatedAt": header.updated_at,
        // Spec 092: `login` or `pass`; the list asks for logins unless the extension says otherwise.
        "type": header.kind.to_string(),
    })
}

/// The SDK's `PasswordItemFull`.
pub(super) fn full(item: SecretItem) -> Value {
    let aliases = aliases_of(item.autofill_aliases.as_deref());
    json!({
        "id": item.id,
        "title": item.title,
        "username": item.username,
        "password": item.password,
        "note": item.note,
        "icon": item.icon,
        "color": item.color,
        "url": item.url,
        "otpSecret": item.otp_secret,
        "otpDigits": item.otp_digits,
        "otpPeriod": item.otp_period,
        "otpAlgorithm": item.otp_algorithm,
        "autofillAliases": aliases,
        "tags": item.tags,
        "keyValues": item.key_values.into_iter().map(|kv| json!({
            "id": kv.id,
            "key": kv.key,
            "value": kv.value,
        })).collect::<Vec<_>>(),
        "expiresAt": item.expires_at,
        "createdAt": item.created_at,
        "updatedAt": item.updated_at,
    })
}
