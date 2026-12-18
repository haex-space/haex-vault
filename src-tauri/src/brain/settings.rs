//! The knowledge-base settings of `brain-core` (permitted sources, revision attempts, archive
//! report age, freshness overrides) as one vault-wide row of `preferences` (haex-brain T069). The
//! project of FR-028 is the vault (haex-brain spec Assumptions): every expert and every device of
//! the vault shares one set, and it syncs as every preference does.
//!
//! The row holds the settings as `brain-core` serialises them, with the keys of the brain CLI's
//! config file. A row that cannot be read or does not pass `brain-core`'s validation counts as
//! absent, which means `brain-core`'s defaults: no source is permitted then.

use brain_core::settings::Settings;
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

/// Keeps new settings in the vault (`settings.knowledge.set`). Checked first: settings that are not
/// valid change nothing. Answers the settings as they count.
pub async fn set(db: &VaultDb, settings: Settings) -> crate::error::Result<Settings> {
    settings
        .validate()
        .map_err(|error| HaexError::InvalidInput {
            reason: error.to_string(),
        })?;
    let kept = settings.clone();
    db.write(move |tx| write(tx, &kept)).await?;
    Ok(settings)
}
