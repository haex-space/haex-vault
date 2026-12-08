//! Regression coverage for CRDT trigger upgrades on an existing vault.
//!
//! haex-crdt bakes the tracked-column list into the `AFTER UPDATE OF
//! <cols>` trigger at install time, and `ensure_triggers_initialized`
//! early-returns when the vault's stored trigger version already equals
//! the one the config passes. A migration that adds a column to a
//! CRDT-tracked table therefore leaves that column *untracked* on every
//! already-provisioned vault unless the trigger version is bumped in
//! lockstep — writes to it never mark the row dirty and never record a
//! per-column HLC, so the value silently fails to reach other devices.
//!
//! Migration `0009_models_add_tokenizer_repo` is exactly that case, and so
//! is `0018_models_add_capabilities`.

// These tests read raw vault state (counts, CRDT columns, the schema) that the
// CRDT write path does not expose.
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use haex_crdt::{
    Database, DatabaseConfig, MigrationName, NoopSignatureProvider, SqlCipherKey,
    StaticMigrationSource, DEFAULT_TRIGGER_VERSION,
};

use haex_lib::identity::{
    haex_migration_source, installation_id_path, HaexBootstrap, HAEX_TRIGGER_VERSION,
};
use haex_lib::instances::vault_config::vault_config;

#[path = "vault_upgrade/extension_storage_and_identity.rs"]
mod extension_storage_and_identity;
#[path = "vault_upgrade/model_triggers.rs"]
mod model_triggers;
#[path = "vault_upgrade/password_triggers.rs"]
mod password_triggers;

const PASSPHRASE: &str = "vault-upgrade-integration-test";
const TOKENIZER_MIGRATION: &str = "0009_models_add_tokenizer_repo";
const CAPABILITIES_MIGRATION: &str = "0018_models_add_capabilities";

/// Opens the vault under `dir` with `source` at `trigger_version`.
fn open_vault(
    dir: &Path,
    source: Arc<dyn haex_crdt::MigrationSource>,
    trigger_version: i32,
) -> Database {
    let db_path: PathBuf = dir.join("vault.db");
    let installation_id = installation_id_path(dir);
    Database::open(DatabaseConfig {
        path: db_path,
        key: SqlCipherKey::new(PASSPHRASE),
        create_if_missing: true,
        bootstrap: Arc::new(HaexBootstrap::new(installation_id).with_alias("test")),
        signature_provider: Arc::new(NoopSignatureProvider),
        migration_source: source,
        trigger_version,
        max_transaction_bytes: haex_crdt::MAX_CRDT_TRANSACTION_BYTES,
        max_value_bytes: haex_crdt::MAX_VALUE_BYTES,
    })
    .expect("vault open")
}

/// The production migration set truncated before `migration`, standing in for
/// a vault provisioned by an older release. Later migrations are excluded as
/// well because they may depend on the migration being modelled as absent.
fn source_without(migration: &str) -> Arc<StaticMigrationSource> {
    let full = haex_migration_source();
    let m: BTreeMap<MigrationName, String> = full
        .0
        .iter()
        .filter(|(name, _)| name.as_str() < migration)
        .map(|(name, sql)| (name.clone(), sql.clone()))
        .collect();
    Arc::new(StaticMigrationSource(m))
}

fn pre_0009_source() -> Arc<StaticMigrationSource> {
    source_without(TOKENIZER_MIGRATION)
}

/// The SQL of the `models` UPDATE trigger as currently installed.
fn models_update_trigger_sql(db: &Database) -> String {
    db.with_connection(|conn| {
        let sql: String = conn.query_row(
            "SELECT sql FROM sqlite_master \
             WHERE type = 'trigger' AND name = 'z_dirty_models_update'",
            [],
            |r| r.get(0),
        )?;
        Ok(sql)
    })
    .expect("models update trigger must exist")
}
