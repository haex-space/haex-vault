//! Extension and storage triggers and the derived identity added when an older vault is reopened.

use super::*;

/// `0023_extensions` (spec 017) introduces nine CRDT-tracked registry tables: a vault provisioned
/// before it must have the `z_dirty_*` triggers on all of them after reopening through the
/// production config (trigger version 15), or an installation would never reach the other devices.
#[test]
fn reopening_a_pre_0023_vault_installs_the_extension_table_triggers() {
    const EXTENSION_TABLES: [&str; 9] = [
        "extensions",
        "extension_bundles",
        "extension_bundle_files",
        "extension_blobs",
        "extension_migrations",
        "extension_permissions",
        "extension_limits",
        "extension_device_status",
        "extension_kv",
    ];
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
        source_without("0023_extensions"),
        DEFAULT_TRIGGER_VERSION,
    );
    for table in EXTENSION_TABLES {
        assert_eq!(trigger_count(&old, table), 0, "{table} does not exist yet");
    }
    drop(old);

    let upgraded = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen upgraded vault");
    for table in EXTENSION_TABLES {
        assert!(
            trigger_count(&upgraded, table) > 0,
            "{table} is CRDT-tracked, but the production open path left it without triggers — \
             its writes will not sync. Bump HAEX_TRIGGER_VERSION."
        );
    }
}

/// `0028_storage_connections` (spec 038) introduces the CRDT-tracked storage connections and
/// storages. A vault from the release before it stores trigger version 17, so only the bump to 18
/// installs their triggers; without them a storage would stay on the device it was created on.
#[test]
fn reopening_a_pre_0028_vault_installs_the_storage_triggers() {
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

    let old = open_vault(dir.path(), source_without("0028_storage_connections"), 17);
    drop(old);

    let upgraded = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen upgraded vault");
    for table in ["haex_storage_connections", "haex_storages"] {
        assert!(
            trigger_count(&upgraded, table) > 0,
            "{table} is CRDT-tracked (spec 038 FR-006), but the production open path left it \
             without triggers — its writes will not sync. Bump HAEX_TRIGGER_VERSION."
        );
    }
}

/// `0031_storage_protocols` (spec 050) adds the protocol and the host key to the CRDT-tracked
/// connections. A vault from before it stores trigger version 19, so only the bump to 20 tracks the
/// new columns; without it a confirmed host key would stay on the device that confirmed it.
#[test]
fn reopening_a_pre_0031_vault_tracks_the_protocol_of_a_connection() {
    let trigger_sql = |db: &Database| -> String {
        db.with_connection(|conn| {
            Ok(conn.query_row(
                "SELECT sql FROM sqlite_master \
                 WHERE type = 'trigger' AND name = 'z_dirty_haex_storage_connections_update'",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("the update trigger of the connections must exist")
    };
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("vault.db");
    let installation_id = installation_id_path(dir.path());

    let old = open_vault(dir.path(), source_without("0031_storage_protocols"), 19);
    assert!(
        !trigger_sql(&old).contains("host_key"),
        "precondition: the pre-0031 trigger must not know the columns yet"
    );
    drop(old);

    let upgraded = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen upgraded vault");
    let sql = trigger_sql(&upgraded);
    assert!(
        sql.contains("protocol") && sql.contains("host_key"),
        "0031 added `protocol` and `host_key` to the CRDT-tracked connections (spec 050 FR-009), \
         but the production open path left them untracked. Bump HAEX_TRIGGER_VERSION.\n{sql}"
    );
}

#[test]
fn a_vault_from_before_spec_024_gets_its_derived_identity_and_first_device_list() {
    let dir = tempfile::tempdir().expect("tempdir");
    let placeholder = [21u8; 32];
    {
        let old = open_vault(
            dir.path(),
            source_without("0021_own_device_sync"),
            DEFAULT_TRIGGER_VERSION,
        );
        old.with_connection(|conn| {
            conn.execute(
                "INSERT INTO vault_identity (id, pubkey, privkey) VALUES (1, ?1, ?2)",
                haex_crdt::rusqlite::params![[3u8; 33].as_slice(), placeholder.as_slice()],
            )?;
            Ok(())
        })
        .expect("placeholder identity");
        old.write(|tx| {
            haex_lib::storage::preferences::insert_or_update(
                tx,
                haex_lib::storage::preferences::PrefScope::Vault,
                "chat.permission_mode",
                "auto",
            )
        })
        .expect("old data");
    }

    let db = open_vault(dir.path(), haex_migration_source(), HAEX_TRIGGER_VERSION);
    haex_lib::sync::genesis::run_after_open(&db, &installation_id_path(dir.path()), true);

    let derived = haex_lib::sync::keys::derive_vault_identity(&placeholder);
    let expected = haex_lib::sync::signing::xonly_public_key(&derived).expect("public key");
    let pubkey = haex_lib::storage::query::read(&db, |r| haex_lib::sync::keys::vault_pubkey(r))
        .expect("read identity")
        .expect("published identity");
    assert_eq!(pubkey, expected);

    let rows = haex_lib::storage::query::read(&db, |r| haex_lib::sync::device_list::load_all(r))
        .expect("device lists");
    let valid = haex_lib::sync::device_list::valid_lists(&rows, &pubkey);
    let effective = haex_lib::sync::device_list::effective(&valid).expect("first list");
    assert_eq!(effective.list.generation, 1);
    assert_eq!(effective.list.devices[0].vault_device_uuid, db.device_id());

    let kept = haex_lib::storage::query::read(&db, |r| {
        haex_lib::storage::preferences::get(
            r,
            haex_lib::storage::preferences::PrefScope::Vault,
            "chat.permission_mode",
        )
    })
    .expect("read preference");
    assert_eq!(
        kept.as_deref(),
        Some("auto"),
        "the old data survives the upgrade"
    );
}
