//! The models a person has hidden from the offers of a provider (spec 121 FR-020 to FR-022): one
//! vault preference per provider, `providers.hidden_models.<provider id>`, a JSON list of model ids.
//! It lives beside the models and not in their rows because a refresh replaces the rows, and a hidden
//! model that a refresh no longer lists must stay recorded as hidden (FR-022); the vault scope shares
//! the choice between the vault's devices, as the favorites of the picker (120).

use std::collections::BTreeSet;

use haex_crdt::{CrdtTransaction, Result};
use uuid::Uuid;

use super::preferences::{self, PrefScope};
use crate::storage::query::Query;

/// The start of every key of this preference.
pub const KEY_PREFIX: &str = "providers.hidden_models.";

/// The preference key of one provider.
pub fn key(provider_id: Uuid) -> String {
    format!("{KEY_PREFIX}{provider_id}")
}

/// The ids in a stored value; anything that is not a JSON list of strings reads as empty, like an
/// absent preference.
pub fn parse(raw: Option<&str>) -> BTreeSet<String> {
    raw.and_then(|text| serde_json::from_str::<Vec<String>>(text).ok())
        .map(|list| list.into_iter().collect())
        .unwrap_or_default()
}

/// The ids hidden under one provider.
pub fn hidden_of(q: &mut impl Query, provider_id: Uuid) -> Result<BTreeSet<String>> {
    let raw = preferences::get(q, PrefScope::Vault, &key(provider_id))?;
    Ok(parse(raw.as_deref()))
}

/// The ids hidden under every provider: what a list across providers filters on.
pub fn hidden_everywhere(q: &mut impl Query) -> Result<BTreeSet<String>> {
    let mut all = BTreeSet::new();
    for row in preferences::list_by_scope(q, PrefScope::Vault)? {
        if row.key.starts_with(KEY_PREFIX) {
            all.extend(parse(row.value.as_deref()));
        }
    }
    Ok(all)
}

/// Stores the ids hidden under a provider; an empty set removes the preference.
pub fn store(
    tx: &mut CrdtTransaction<'_>,
    provider_id: Uuid,
    ids: &BTreeSet<String>,
) -> Result<()> {
    let key = key(provider_id);
    if ids.is_empty() {
        preferences::delete(tx, PrefScope::Vault, &key)?;
    } else {
        let list: Vec<&String> = ids.iter().collect();
        let text = serde_json::to_string(&list)
            .map_err(|e| haex_crdt::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        preferences::insert_or_update(tx, PrefScope::Vault, &key, &text)?;
    }
    Ok(())
}

/// Forgets what was hidden under a provider that is removed (spec 121 FR-019).
pub fn forget_provider(tx: &mut CrdtTransaction<'_>, provider_id: Uuid) -> Result<()> {
    preferences::delete(tx, PrefScope::Vault, &key(provider_id))?;
    Ok(())
}
