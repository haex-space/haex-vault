//! CRDT triggers installed for password tables when an older vault is reopened.

use super::*;

/// `0022_passwords` introduces twelve CRDT-tracked tables: a vault provisioned before it must have
/// the `z_dirty_*` triggers on all of them after reopening through the production config (trigger
/// version 14), or nothing written to the password manager would ever sync.
#[test]
fn reopening_a_pre_0022_vault_installs_the_password_table_triggers() {
    const PASSWORD_TABLES: [&str; 12] = [
        "haex_passwords_item_details",
        "haex_passwords_item_key_values",
        "haex_passwords_groups",
        "haex_passwords_group_items",
        "haex_passwords_binaries",
        "haex_passwords_item_binaries",
        "haex_passwords_item_snapshots",
        "haex_passwords_snapshot_binaries",
        "haex_passwords_generator_presets",
        "haex_passwords_tags",
        "haex_passwords_item_tags",
        "haex_passwords_passkeys",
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
        source_without("0022_passwords"),
        DEFAULT_TRIGGER_VERSION,
    );
    for table in PASSWORD_TABLES {
        assert_eq!(trigger_count(&old, table), 0, "{table} does not exist yet");
    }
    drop(old);

    let upgraded = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen upgraded vault");
    for table in PASSWORD_TABLES {
        assert!(
            trigger_count(&upgraded, table) > 0,
            "{table} is CRDT-tracked, but the production open path left it without triggers — \
             its writes will not sync. Bump HAEX_TRIGGER_VERSION."
        );
    }
}

/// `0026_passwords_refs` (spec 036) introduces the CRDT-tracked `haex_passwords_passkey_links`. A
/// vault provisioned by the release before it already stores trigger version 15, so only the bump
/// to 16 makes the production open path install the table's triggers; without them a link would
/// never reach the other devices.
#[test]
fn reopening_a_pre_0026_vault_installs_the_passkey_link_triggers() {
    const TABLE: &str = "haex_passwords_passkey_links";
    let trigger_count = |db: &Database| -> i64 {
        db.with_connection(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master \
                 WHERE type = 'trigger' AND name LIKE 'z_dirty_' || ?1 || '_%'",
                [TABLE],
                |r| r.get(0),
            )?)
        })
        .expect("count triggers")
    };
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("vault.db");
    let installation_id = installation_id_path(dir.path());

    let old = open_vault(dir.path(), source_without("0026_passwords_refs"), 15);
    assert_eq!(trigger_count(&old), 0, "{TABLE} does not exist yet");
    drop(old);

    let upgraded = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen upgraded vault");
    assert!(
        trigger_count(&upgraded) > 0,
        "{TABLE} is CRDT-tracked, but the production open path left it without triggers — its \
         writes will not sync. Bump HAEX_TRIGGER_VERSION."
    );
    let installed = trigger_count(&upgraded);
    drop(upgraded);

    let again = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen the vault a second time");
    assert_eq!(
        trigger_count(&again),
        installed,
        "a second open changes nothing"
    );
}

#[test]
fn reopening_a_pre_0027_vault_tracks_the_owner_of_a_password_entry() {
    let trigger_sql = |db: &Database| -> String {
        db.with_connection(|conn| {
            Ok(conn.query_row(
                "SELECT sql FROM sqlite_master \
                 WHERE type = 'trigger' AND name = 'z_dirty_haex_passwords_item_details_update'",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("the update trigger of the entries must exist")
    };
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("vault.db");
    let installation_id = installation_id_path(dir.path());

    let old = open_vault(dir.path(), source_without("0027_passwords_owner"), 16);
    assert!(
        !trigger_sql(&old).contains("owner"),
        "precondition: the pre-0027 trigger must not know the column yet"
    );
    drop(old);

    let upgraded = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen upgraded vault");
    let sql = trigger_sql(&upgraded);
    assert!(
        sql.contains("owner"),
        "0027 added `owner` to the CRDT-tracked entries (spec 038, rule Z14), but the production \
         open path left it untracked — an owner set on one device would not reach the others. \
         Bump HAEX_TRIGGER_VERSION.\n{sql}"
    );
}

/// `0061_passwords_pass` (spec 092) adds `kind` to the CRDT-tracked entries and two tracked tables.
/// A vault from the release before it stores trigger version 39, so only the bump to 40 makes the
/// column travel and installs the triggers of the new tables; without them a pass would stay on the
/// device it was made on.
#[test]
fn reopening_a_pre_0061_vault_tracks_kind_and_the_pass_tables() {
    let trigger_sql = |db: &Database, name: &str| -> Option<String> {
        db.with_connection(|conn| {
            let mut stmt =
                conn.prepare("SELECT sql FROM sqlite_master WHERE type = 'trigger' AND name = ?1")?;
            let mut rows = stmt.query([name])?;
            Ok(match rows.next()? {
                Some(row) => Some(row.get::<_, String>(0)?),
                None => None,
            })
        })
        .expect("read the triggers")
    };
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("vault.db");
    let installation_id = installation_id_path(dir.path());

    let old = open_vault(dir.path(), source_without("0061_passwords_pass"), 39);
    let update = "z_dirty_haex_passwords_item_details_update";
    assert!(
        !trigger_sql(&old, update)
            .unwrap_or_default()
            .contains("kind"),
        "precondition: the pre-0061 trigger must not know the column yet"
    );
    drop(old);

    let upgraded = Database::open(vault_config(PASSPHRASE, &db_path, &installation_id, false))
        .expect("reopen upgraded vault");
    let sql = trigger_sql(&upgraded, update).expect("the update trigger of the entries");
    assert!(
        sql.contains("kind"),
        "0061 added `kind` to the CRDT-tracked entries (spec 092), but the production open path \
         left it untracked. Bump HAEX_TRIGGER_VERSION.\n{sql}"
    );
    for table in [
        "haex_passwords_pass_details",
        "haex_passwords_pass_barcodes",
    ] {
        for suffix in ["insert", "update", "delete"] {
            let name = format!("z_dirty_{table}_{suffix}");
            assert!(
                trigger_sql(&upgraded, &name).is_some(),
                "{name} is missing after the upgrade: the table would not sync"
            );
        }
    }
}
