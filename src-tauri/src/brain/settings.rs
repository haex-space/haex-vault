//! The knowledge-base settings of `brain-core` (permitted sources, revision attempts, archive
//! report age, freshness overrides) as one vault-wide row of `preferences` (haex-brain T069). The
//! project of FR-028 is the vault (haex-brain spec Assumptions): every expert and every device of
//! the vault shares one set, and it syncs as every preference does.
//!
//! The row holds the settings as `brain-core` serialises them. A row that cannot be read or does not pass `brain-core`'s validation counts as
//! absent, which means `brain-core`'s defaults: no source is permitted then.

use brain_core::settings::Settings;
use brain_sources::pattern::AddressPattern;
use haex_crdt::CrdtTransaction;

use crate::error::HaexError;
use crate::storage::preferences::{self, PrefScope};
use crate::storage::query::Query;
use crate::vault_gate::VaultDb;

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;

/// The vault-wide row of the knowledge-base settings.
pub const KEY: &str = "brain.settings";

fn settings_of(text: &str) -> Option<Settings> {
    serde_json::from_str::<Settings>(text)
        .ok()
        .filter(|settings| settings.validate().is_ok())
}

/// The settings of the vault as they count: `brain-core`'s defaults while it has none or an
/// unusable one.
pub fn read(q: &mut impl Query) -> haex_crdt::Result<Settings> {
    Ok(preferences::get(q, PrefScope::Vault, KEY)?
        .as_deref()
        .and_then(settings_of)
        .unwrap_or_default())
}

/// Keeps the settings in the vault. The caller has validated them.
pub fn write(tx: &mut CrdtTransaction<'_>, settings: &Settings) -> haex_crdt::Result<()> {
    let text = serde_json::to_string(settings)
        .map_err(|error| haex_crdt::Error::consumer(error.to_string()))?;
    preferences::insert_or_update(tx, PrefScope::Vault, KEY, &text)?;
    Ok(())
}

/// The settings of the open vault. A source is permitted (FR-028) when
/// `brain_sources::permit::SettingsPermit::new(&settings)` says so.
pub async fn load(db: &VaultDb) -> crate::error::Result<Settings> {
    db.read(|q| read(q)).await
}

/// Keeps changes made from `base` to `settings`, applying only those fields to the latest vault
/// value. This lets independent edits from two devices commute instead of replacing each other's
/// stale snapshots.
pub async fn set(
    db: &VaultDb,
    base: Settings,
    settings: Settings,
) -> crate::error::Result<Settings> {
    settings
        .validate()
        .map_err(|error| HaexError::InvalidInput {
            reason: error.to_string(),
        })?;
    // Only new entries: a stored one that is no pattern permits nothing and can be removed.
    for added in settings
        .permitted_sources
        .iter()
        .filter(|source| !base.permitted_sources.contains(source))
    {
        AddressPattern::parse(added).map_err(|error| HaexError::InvalidInput {
            reason: error.to_string(),
        })?;
    }
    let kept = db
        .write(move |tx| {
            let mut latest = read(tx)?;
            if base.permitted_sources != settings.permitted_sources {
                let removed: Vec<_> = base
                    .permitted_sources
                    .iter()
                    .filter(|source| !settings.permitted_sources.contains(source))
                    .cloned()
                    .collect();
                latest
                    .permitted_sources
                    .retain(|source| !removed.contains(source));
                for source in settings
                    .permitted_sources
                    .iter()
                    .filter(|source| !base.permitted_sources.contains(source))
                {
                    if !latest.permitted_sources.contains(source) {
                        latest.permitted_sources.push(source.clone());
                    }
                }
            }
            if base.max_revision_attempts != settings.max_revision_attempts {
                latest.max_revision_attempts = settings.max_revision_attempts;
            }
            if base.archive_report_max_age_days != settings.archive_report_max_age_days {
                latest.archive_report_max_age_days = settings.archive_report_max_age_days;
            }
            for claim_type in base
                .freshness
                .keys()
                .chain(settings.freshness.keys())
                .collect::<std::collections::BTreeSet<_>>()
            {
                if base.freshness.get(claim_type) != settings.freshness.get(claim_type) {
                    match settings.freshness.get(claim_type) {
                        Some(days) => {
                            latest.freshness.insert(*claim_type, *days);
                        }
                        None => {
                            latest.freshness.remove(claim_type);
                        }
                    }
                }
            }
            latest
                .validate()
                .map_err(|error| haex_crdt::Error::consumer(error.to_string()))?;
            write(tx, &latest)?;
            Ok(latest)
        })
        .await?;
    Ok(kept)
}
