//! CRDT triggers installed for model tables when an older vault is reopened.

use super::*;

#[test]
fn reopening_a_pre_0009_vault_tracks_tokenizer_repo() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("vault.db");
    let installation_id = installation_id_path(dir.path());

    // Provision the vault as an older haex-vault release would have: no 0009,
    // triggers installed against the pre-0009 `models` shape.
    let old = open_vault(dir.path(), pre_0009_source(), DEFAULT_TRIGGER_VERSION);
    assert!(
        !models_update_trigger_sql(&old).contains("tokenizer_repo"),
        "precondition: the pre-0009 trigger must not know the column yet"
    );
    drop(old);

    // Reopen through the *production* config — the same one
    // `open_instance` uses. Migration 0009 adds the column, and the
    // trigger version must be high enough that the triggers are rewritten
    // against the migrated schema.
    let upgraded = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen upgraded vault");
    let sql = models_update_trigger_sql(&upgraded);
    assert!(
        sql.contains("tokenizer_repo"),
        "0009 added `tokenizer_repo` to the CRDT-tracked `models` table, but the \
         production open path left the trigger untracked — writes to it will not \
         sync. Bump HAEX_TRIGGER_VERSION.\n{sql}"
    );
}

/// The negative control: reopening at the version the vault already
/// stores is precisely what leaves the column untracked. This is the bug
/// the bump fixes, and it documents why the constant must move whenever a
/// migration reshapes a CRDT-tracked table.
#[test]
fn reopening_without_a_version_bump_leaves_tokenizer_repo_untracked() {
    let dir = tempfile::tempdir().expect("tempdir");

    let old = open_vault(dir.path(), pre_0009_source(), DEFAULT_TRIGGER_VERSION);
    drop(old);

    let stale = open_vault(dir.path(), haex_migration_source(), DEFAULT_TRIGGER_VERSION);
    assert!(
        !models_update_trigger_sql(&stale).contains("tokenizer_repo"),
        "ensure_triggers_initialized is expected to early-return here; if this \
         now passes, haex-crdt changed its upgrade semantics and \
         HAEX_TRIGGER_VERSION may no longer be needed"
    );
}

/// Same upgrade path for `0018_models_add_capabilities`: a vault provisioned
/// before it must have `capabilities_json` tracked after reopening through
/// the production config, or a capability refresh on one device would never
/// reach the user's other devices.
#[test]
fn reopening_a_pre_0018_vault_tracks_capabilities_json() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("vault.db");
    let installation_id = installation_id_path(dir.path());

    let old = open_vault(
        dir.path(),
        source_without(CAPABILITIES_MIGRATION),
        DEFAULT_TRIGGER_VERSION,
    );
    assert!(
        !models_update_trigger_sql(&old).contains("capabilities_json"),
        "precondition: the pre-0018 trigger must not know the column yet"
    );
    drop(old);

    let upgraded = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen upgraded vault");
    let sql = models_update_trigger_sql(&upgraded);
    assert!(
        sql.contains("capabilities_json"),
        "0018 added `capabilities_json` to the CRDT-tracked `models` table, but the \
         production open path left the trigger untracked — capability records will \
         not sync. Bump HAEX_TRIGGER_VERSION.\n{sql}"
    );
}

/// `0062_extension_default_model` (spec 055) adds the CRDT-tracked `extension_default_model`. A
/// vault from the release before it stores trigger version 40, so only the bump to 41 installs the
/// triggers; without them the default model of an extension would stay on the device that set it.
#[test]
fn reopening_a_pre_0062_vault_tracks_the_default_model_table() {
    let trigger_count = |db: &Database, table: &str| -> i64 {
        db.with_connection(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master \
                 WHERE type = 'trigger' AND name LIKE 'z_dirty_' || ?1 || '_%'",
                [table],
                |r| r.get(0),
            )?)
        })
        .expect("count triggers")
    };
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("vault.db");
    let installation_id = installation_id_path(dir.path());

    let old = open_vault(
        dir.path(),
        source_without("0062_extension_default_model"),
        40,
    );
    assert_eq!(trigger_count(&old, "extension_default_model"), 0);
    drop(old);

    let upgraded = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen upgraded vault");
    assert!(
        trigger_count(&upgraded, "extension_default_model") > 0,
        "extension_default_model is CRDT-tracked (spec 055 FR-007), but the production open path \
         left it without triggers: its writes will not sync. Bump HAEX_TRIGGER_VERSION."
    );
}
