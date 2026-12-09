//! What only the tests need of `act_entry_fill`: helpers that are no part of the app.

use super::*;

/// The names of the fields of `item` that hold a value (the TOTP as its marker) and its own
/// autofill aliases.
pub(crate) fn keys_of(item: &SecretItem, has_totp: bool) -> EntryKeys {
    let fields = fields_of(item);
    EntryKeys {
        keys: fields
            .iter()
            .filter(|(_, value)| value.as_str().is_some_and(|text| !text.is_empty()))
            .map(|(key, _)| key.clone())
            .collect(),
        aliases: serde_json::from_value(aliases_of(item)).unwrap_or_default(),
        has_totp,
    }
}
