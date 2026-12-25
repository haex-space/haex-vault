//! Upgrade test of `0077_single_column_keys` (spec 118, data-model.md).
//!
//! haex-crdt 0.6 refuses to open a store whose synced tables still have the old natural keys, so
//! a vault from before 0077 cannot be built by opening a truncated migration set. The test builds
//! a current vault, takes the seven tables back to their columns before 0077 through the raw
//! connection, forgets that 0077 and its 0084 follow-up ran, and opens the vault again.

// The test rebuilds tables and edits the migration journal, which the CRDT write path does not
// expose.
#![allow(clippy::disallowed_methods)]

use haex_crdt::rusqlite::params;
use haex_crdt::rusqlite::types::Value;
use haex_crdt::Database;

use super::migrations_tests::{column_names, device_of, open};
use crate::identity::haex_migration_source;
use crate::sync::row_ids::{row_id, row_id_sql, text_row_id};

const TABLES: [&str; 7] = [
    "preferences",
    "vault_key_envelopes",
    "haex_passwords_pass_details",
    "haex_passwords_group_items",
    "haex_contacts_phone_runs",
    "extension_kv",
    "model_checks",
];

/// Takes `table` back to its columns before 0077: every column but `id`, and no derived key.
fn drop_derived_key(db: &Database, table: &str) {
    let columns: Vec<String> = column_names(db, table)
        .into_iter()
        .filter(|column| column != "id")
        .collect();
    let columns = columns.join(", ");
    db.with_connection(|conn| {
        conn.execute_batch(&format!(
            "CREATE TABLE {table}_old AS SELECT {columns} FROM {table};
             DROP TABLE {table};
             ALTER TABLE {table}_old RENAME TO {table};"
        ))?;
        Ok(())
    })
    .expect("rebuild without the derived key");
}

fn forget_single_column_key_migrations(db: &Database) {
    db.with_connection(|conn| {
        conn.execute(
            "DELETE FROM haex_app_migrations_no_sync \
             WHERE migration_name IN (?1, ?2)",
            params!["0077_single_column_keys", "0084_natural_key_merge_indexes"],
        )?;
        Ok(())
    })
    .expect("forget the single-column-key migrations");
}

/// `(id, key, value, row HLC)` of every preference, by key.
fn preferences(db: &Database) -> Vec<(String, String, String, String)> {
    db.with_connection(|conn| {
        let mut stmt =
            conn.prepare("SELECT id, key, value, haex_hlc_no_sync FROM preferences ORDER BY key")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .expect("read preferences")
}

/// `(id, sender, row HLC)` of the one envelope.
fn envelope(db: &Database) -> (String, Vec<u8>, String) {
    db.with_connection(|conn| {
        Ok(conn.query_row(
            "SELECT id, sender, haex_hlc_no_sync FROM vault_key_envelopes",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?)
    })
    .expect("read the envelope")
}

/// The primary key columns of `table`.
fn primary_key(db: &Database, table: &str) -> Vec<String> {
    db.with_connection(|conn| {
        let mut stmt =
            conn.prepare("SELECT name FROM pragma_table_info(?1) WHERE pk > 0 ORDER BY pk")?;
        let rows = stmt.query_map(params![table], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .expect("read the primary key")
}

fn index_exists(db: &Database, name: &str) -> bool {
    db.with_connection(|conn| {
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
            params![name],
            |r| r.get::<_, i64>(0),
        )?)
    })
    .expect("query sqlite_master")
        > 0
}

#[test]
fn an_upgraded_vault_keys_its_rows_by_the_derived_id_and_keeps_their_hlcs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let passphrase = uuid::Uuid::new_v4().to_string();
    let db = open(dir.path(), &passphrase, true, haex_migration_source());
    let device = device_of(&db, dir.path()).to_string();
    db.write(|tx| {
        for (key, value) in [("ui.theme", "dark"), ("ui.locale", "de")] {
            tx.execute(
                concat!(
                    "INSERT INTO preferences (id, vault_device_uuid, key, value) VALUES (",
                    row_id_sql!("preferences", "?1, ?2"),
                    ", ?1, ?2, ?3)"
                ),
                params![device, key, value],
            )?;
        }
        tx.execute(
            concat!(
                "INSERT INTO vault_key_envelopes \
                 (id, key_id, recipient, sender, envelope, device_list_hash, authorization) \
                 VALUES (",
                row_id_sql!("vault_key_envelopes", "?1, ?2"),
                ", ?1, ?2, ?3, 'sealed', ?4, ?5)"
            ),
            params![
                vec![1u8; 16],
                vec![2u8; 32],
                vec![3u8; 32],
                vec![4u8; 32],
                vec![5u8; 64]
            ],
        )?;
        Ok(())
    })
    .expect("seed");
    let preferences_before = preferences(&db);
    let envelope_before = envelope(&db);
    for table in TABLES {
        drop_derived_key(&db, table);
    }
    forget_single_column_key_migrations(&db);
    drop(db);

    let db = open(dir.path(), &passphrase, false, haex_migration_source());
    for table in TABLES {
        assert_eq!(
            primary_key(&db, table),
            vec!["id"],
            "{table} is keyed by id"
        );
        assert_eq!(column_names(&db, table)[0], "id", "{table} starts with id");
    }
    assert!(index_exists(&db, "idx_preferences_key"));
    assert!(index_exists(&db, "idx_pw_group_items_group"));
    assert!(index_exists(
        &db,
        "idx_haex_passwords_pass_details_parent_id"
    ));

    let preferences_after = preferences(&db);
    assert_eq!(
        preferences_after, preferences_before,
        "same rows, ids and HLCs"
    );
    for (id, key, _, _) in &preferences_after {
        assert_eq!(
            id,
            &text_row_id("preferences", &[&device, key]).expect("row id"),
            "{key}"
        );
    }
    let envelope_after = envelope(&db);
    assert_eq!(envelope_after, envelope_before);
    let expected = row_id(
        "vault_key_envelopes",
        &[Value::Blob(vec![1u8; 16]), Value::Blob(vec![2u8; 32])],
    )
    .expect("row id");
    assert_eq!(envelope_after.0, expected);
}
