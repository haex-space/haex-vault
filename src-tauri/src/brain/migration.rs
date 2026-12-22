//! The brain's schema migrations as part of the vault's migration source (haex-brain T066).
//!
//! `brain-store` embeds its numbered `schema/NNNN_name.sql` files. Each one is registered here under
//! `brain_NNNN_name` with its SQL as it ships, never copied into the vault. The `vault_` migration
//! adds a haex-crdt 0.9 compatibility index after the brain migrations, without changing their
//! frozen contents. haex-crdt applies a source's pending migrations in the order of their names:
//! numeric vault migrations and the `brain_` migrations run first, so `0002_known_devices` exists
//! before the brain's device-scoped tables; the `vault_` compatibility migration runs afterward.
//!
//! haex-crdt records them in the vault's ledger `haex_app_migrations_no_sync`, the only one: brain
//! keeps no ledger of its own (haex-brain research R17).
//!
//! The brain's tables without the suffix are CRDT-tracked; its `_no_sync` tables follow ADR-0018
//! with a foreign key to `known_devices` (`ON DELETE CASCADE`). `claim_fts_no_sync` is the
//! exception: an FTS5 virtual table cannot carry a foreign key, so `brain-store` checks its device
//! before every write.

use std::collections::BTreeMap;

use haex_crdt::MigrationName;

#[cfg(test)]
#[path = "migration_tests.rs"]
mod tests;

/// What every brain migration name starts with.
pub const BRAIN_MIGRATION_PREFIX: &str = "brain_";

/// The name of the brain migration file `file_name` in the vault's migration source.
fn vault_name(file_name: &str) -> MigrationName {
    let stem = file_name.strip_suffix(".sql").unwrap_or(file_name);
    MigrationName::from(format!("{BRAIN_MIGRATION_PREFIX}{stem}"))
}

/// Adds the brain's numbered migrations to the vault's migration set `m`.
pub fn register(m: &mut BTreeMap<MigrationName, String>) {
    let migrations = brain_store::migrate::shared_migrations()
        .expect("brain-store ships its migrations numbered once each");
    for migration in migrations {
        m.insert(vault_name(migration.name), migration.sql.to_owned());
    }
    m.insert(
        MigrationName::from("vault_0001_archive_location_report_merge"),
        include_str!("migrations/vault_0001_archive_location_report_merge.sql").to_owned(),
    );
    m.insert(
        MigrationName::from("vault_0002_claim_derivation_merge"),
        include_str!("migrations/vault_0002_claim_derivation_merge.sql").to_owned(),
    );
    m.insert(
        MigrationName::from("vault_0003_brain_unique_merge_indexes"),
        include_str!("migrations/vault_0003_brain_unique_merge_indexes.sql").to_owned(),
    );
}
