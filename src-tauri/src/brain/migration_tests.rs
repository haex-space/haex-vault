//! Tests of the brain's migrations in the vault (haex-brain T066): FTS5 is in the vault build, the
//! brain's migrations follow `0002_known_devices` in brain's order, apply once and land only in the
//! vault's ledger, a row lands in every synchronised brain table under haex-crdt's triggers, and a
//! deleted device takes its device-local rows with it.

// These tests read `sqlite_master`, `pragma_*` and the migration ledger directly, which the CRDT
// write path does not expose.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;

use haex_crdt::rusqlite::{params, Connection};
use haex_crdt::{Database, DatabaseConfig, MigrationSource, SqlCipherKey, TestSigner};
use uuid::Uuid;

use super::{vault_name, BRAIN_MIGRATION_PREFIX};
use crate::identity::{
    haex_migration_source, installation_id_path, read_or_mint_installation_uuid, HaexBootstrap,
    HAEX_TRIGGER_VERSION,
};
use crate::storage::{known_devices, query};

const PASSPHRASE: &str = "brain-migrations-test";

#[path = "migration_rows.rs"]
mod rows;
use rows::ROWS;

fn hash(c: char) -> String {
    c.to_string().repeat(64)
}

fn fill(values: &str, device: Uuid) -> String {
    values
        .replace("$A", &hash('a'))
        .replace("$B", &hash('b'))
        .replace("$C", &hash('c'))
        .replace("$DEVICE", &device.to_string())
}

fn open(dir: &Path, create: bool) -> Database {
    Database::open(DatabaseConfig {
        path: dir.join("vault.db"),
        key: SqlCipherKey::new(PASSPHRASE),
        create_if_missing: create,
        bootstrap: Arc::new(HaexBootstrap::new(installation_id_path(dir))),
        signature_provider: Arc::new(TestSigner::new(&Uuid::new_v4().to_string())),
        migration_source: haex_migration_source(),
        trigger_version: HAEX_TRIGGER_VERSION,
        max_transaction_bytes: haex_crdt::MAX_CRDT_TRANSACTION_BYTES,
        max_value_bytes: haex_crdt::MAX_VALUE_BYTES,
        hold_limits: haex_crdt::HoldLimits::default(),
        hold_policy: Arc::new(haex_crdt::NoHoldPolicy),
    })
    .expect("open the test vault")
}

fn this_device(db: &Database, dir: &Path) -> Uuid {
    let installation =
        read_or_mint_installation_uuid(&installation_id_path(dir)).expect("installation uuid");
    query::read(db, |r| {
        known_devices::get_vault_device_uuid(r, installation)
    })
    .expect("read vault_device_uuid")
    .expect("bootstrap registered this installation")
}

/// The brain's migrations as the vault names them, in brain's numeric order.
fn expected_names() -> Vec<String> {
    brain_store::migrate::shared_migrations()
        .expect("brain migrations")
        .iter()
        .map(|m| vault_name(m.name).0)
        .collect()
}

/// The tables the brain's migrations leave, by name: a table a later statement drops is gone, and
/// one created again after its drop (a table rebuild) is listed once.
fn brain_tables() -> Vec<String> {
    let mut tables: Vec<String> = Vec::new();
    for migration in brain_store::migrate::shared_migrations().expect("brain migrations") {
        for line in migration.sql.lines() {
            let name = |rest: &str| {
                rest.trim_end_matches(';')
                    .split_whitespace()
                    .next()
                    .map(str::to_owned)
            };
            if let Some(dropped) = line.strip_prefix("DROP TABLE ").and_then(name) {
                tables.retain(|table| *table != dropped);
                continue;
            }
            let created = line
                .strip_prefix("CREATE TABLE ")
                .or_else(|| line.strip_prefix("CREATE VIRTUAL TABLE "))
                .and_then(name);
            if let Some(created) = created {
                tables.push(created);
            }
        }
    }
    tables
}

fn brain_ledger(db: &Database) -> Vec<String> {
    db.with_connection(|conn| {
        let mut stmt = conn.prepare(
            "SELECT migration_name FROM haex_app_migrations_no_sync \
             WHERE substr(migration_name, 1, length(?1)) = ?1 ORDER BY rowid",
        )?;
        let names = stmt
            .query_map(params![BRAIN_MIGRATION_PREFIX], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(names)
    })
    .expect("read the vault ledger")
}

fn table_exists(db: &Database, name: &str) -> bool {
    db.with_connection(|conn| {
        Ok(conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = ?1)",
            params![name],
            |row| row.get::<_, bool>(0),
        )?)
    })
    .expect("read sqlite_master")
}

fn count(db: &Database, sql: &str) -> i64 {
    db.with_connection(|conn| Ok(conn.query_row(sql, [], |row| row.get(0))?))
        .expect("count")
}

#[test]
fn fts5_is_available_in_the_vault_build() {
    let conn = Connection::open_in_memory().expect("in-memory database");
    conn.execute_batch(
        "CREATE VIRTUAL TABLE t USING fts5(text, tokenize = 'unicode61 remove_diacritics 2');
         INSERT INTO t (text) VALUES ('Das Pendel schwingt über der Mitte');",
    )
    .expect("the vault's SQLite build has FTS5");
    let hits: i64 = conn
        .query_row("SELECT COUNT(*) FROM t WHERE t MATCH 'uber'", [], |r| {
            r.get(0)
        })
        .expect("match");
    assert_eq!(hits, 1);
}

#[test]
fn brain_migrations_follow_known_devices_in_brain_order() {
    let source = haex_migration_source();
    let names: Vec<String> = source
        .list_migrations()
        .expect("list migrations")
        .into_iter()
        .map(|n| n.0)
        .collect();
    let known_devices = names
        .iter()
        .position(|n| n == "0002_known_devices")
        .expect("the vault creates known_devices");
    let brain: Vec<(usize, &String)> = names
        .iter()
        .enumerate()
        .filter(|(_, n)| n.starts_with(BRAIN_MIGRATION_PREFIX))
        .collect();
    assert!(brain.iter().all(|(i, _)| *i > known_devices), "{names:?}");
    let listed: Vec<String> = brain.iter().map(|(_, n)| (*n).clone()).collect();
    assert_eq!(
        listed,
        expected_names(),
        "every brain migration, in brain's order"
    );

    for migration in brain_store::migrate::shared_migrations().expect("brain migrations") {
        let sql = source
            .load_migration(&vault_name(migration.name))
            .expect("load");
        assert_eq!(sql, migration.sql, "{} ships unchanged", migration.name);
    }
}

/// SHA-256 of each brain migration as it shipped when this vault first applied it (line endings
/// as LF). haex-crdt stores the digest of every applied migration and refuses to open a vault whose
/// source changed it (`MigrationContentDrift`). The comparison above reads the SQL from the same
/// crate, so a bump of the `brain-store` revision that edits an applied file would pass it; this
/// pins the content on the vault's side.
const FROZEN_DIGESTS: &[(&str, &str)] = &[
    (
        "0000_base.sql",
        "e7821896aa6cc592171661fc978074477ad5934be93a0e20f93da986a6ad0ea9",
    ),
    (
        "0001_wiki.sql",
        "5d56e6ead2da33e535d05a5b8d633da12c2a79cebc47da5ae833ac04f2938518",
    ),
    (
        "0002_sources.sql",
        "a536f1944f07d606c2081e7e6feaf0f6482bddeba936a79609895458db19c81c",
    ),
    (
        "0003_page_link_immutability.sql",
        "0ffdac11bcd2589b85d40b492e12884fdbe85340fe864b9fb8c022b6c7dc2abd",
    ),
    (
        "0004_page_text.sql",
        "30aa73bd450c22d5a041665989d55724b383828d1cdd00ade739f50b8bff6d13",
    ),
    (
        "0005_wiki_merge_indexes.sql",
        "621211ce1249e07e4857cd2fa0bdd4692cb2ddb17f9e2d4e4cdb1ce02b84d61c",
    ),
    (
        "0006_source_merge_indexes.sql",
        "94c494edba69d10c040c5976fd0203b0855df88734c1ef3103ba199a65569cf4",
    ),
    (
        "0007_page_text_merge_indexes.sql",
        "34d060bab48bcb533119a22f6c44c0c0db3633904b06c896aac9e58a1aecdaa5",
    ),
    (
        "0008_triggers_allow_sync.sql",
        "22aaf0fc822694f165d99330bba4482f9a3f1e74b671f4a46dea1387c285bec9",
    ),
    (
        "0009_free_text_position.sql",
        "2a2afb803a59c5ad0b1d3537c15d37ef5f96d09e2b1c28d838a33c085908e19d",
    ),
    (
        "0010_disagreements.sql",
        "d7ab022786790386b62ca0df6860ca409459f8d76dbad3d977249802c7f9e234",
    ),
    (
        "0011_model_records.sql",
        "a5b53b58148d1828215affb54c37cd93518fc5ef64943ad5569e6574c86856a4",
    ),
    (
        "0012_model_record_removal.sql",
        "ed359411ee7129809d1cea245ca33cadd5c0d3a676354a0ea7041a5d2a0281cb",
    ),
    (
        "0013_disagreement_model_record.sql",
        "52edfbef702a18394be0ffc8bc03df11d4bf8ef62fd070daf337582455e1e2ec",
    ),
    (
        "0014_settlement_history.sql",
        "8a1c6ba083b60ae44c668909bd14d82288ce4d69108f49a3632a5cba45f47ec9",
    ),
    (
        "0015_page_name_and_trash.sql",
        "c0121fe6a8db45973e732b1faa4dbbd0b9c9b4b28f7bbbad1b790c8ceaeef807",
    ),
];

#[test]
fn applied_brain_migrations_keep_their_content() {
    use sha2::{Digest, Sha256};

    let migrations = brain_store::migrate::shared_migrations().expect("brain migrations");
    for (file, digest) in FROZEN_DIGESTS {
        let migration = migrations
            .iter()
            .find(|m| m.name == *file)
            .unwrap_or_else(|| panic!("{file} still ships"));
        let lf = migration.sql.replace("\r\n", "\n");
        let actual: String = Sha256::digest(lf.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            &actual, digest,
            "{file} changed after the vault applied it: haex-crdt would refuse to open the vault; \
             a change goes into a new numbered migration"
        );
    }
    // A new file is pinned here when this vault first ships it.
    for migration in &migrations {
        assert!(
            FROZEN_DIGESTS
                .iter()
                .any(|(file, _)| *file == migration.name),
            "{} ships without a pinned digest",
            migration.name
        );
    }
}

#[test]
fn brain_migrations_apply_once_into_the_vault_ledger_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path(), true);
    assert_eq!(
        brain_ledger(&db),
        expected_names(),
        "applied in brain's order"
    );
    assert!(
        !table_exists(&db, "brain_schema_migrations"),
        "no second ledger"
    );
    for table in brain_tables() {
        assert!(table_exists(&db, &table), "{table} exists");
    }
    drop(db);

    let db = open(dir.path(), false);
    assert_eq!(brain_ledger(&db), expected_names(), "nothing ran twice");
    assert!(!table_exists(&db, "brain_schema_migrations"));
}

#[test]
fn a_row_lands_in_every_synchronised_brain_table() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path(), true);
    let device = this_device(&db, dir.path());

    db.write(|tx| {
        for (table, columns, values) in ROWS {
            let values = fill(values, device);
            tx.execute(
                &format!("INSERT INTO {table} ({columns}) VALUES ({values})"),
                params![],
            )?;
        }
        Ok(())
    })
    .expect("write a row into every synchronised brain table");

    let synced: Vec<String> = brain_tables()
        .into_iter()
        .filter(|t| !t.ends_with("_no_sync"))
        .collect();
    for table in &synced {
        assert!(ROWS.iter().any(|(t, _, _)| t == table), "{table} has a row");
        let unstamped = count(
            &db,
            &format!("SELECT COUNT(*) FROM {table} WHERE haex_hlc_no_sync IS NULL"),
        );
        let rows = count(&db, &format!("SELECT COUNT(*) FROM {table}"));
        assert!(
            rows > 0 && unstamped == 0,
            "{table}: haex-crdt stamped its rows"
        );
    }
}

#[test]
fn deleting_a_device_removes_its_device_local_rows() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path(), true);
    let this = this_device(&db, dir.path());
    let other = Uuid::new_v4();

    db.write(|tx| {
        tx.execute(
            "INSERT INTO known_devices (installation_uuid, vault_device_uuid, alias, first_seen) \
             VALUES (?1, ?2, NULL, 1)",
            params![Uuid::new_v4().to_string(), other.to_string()],
        )?;
        tx.execute(
            "INSERT INTO blob (sha256, size) VALUES (?1, 3)",
            params![hash('a')],
        )?;
        for device in [this, other] {
            tx.execute(
                "INSERT INTO blob_location_no_sync \
                 (sha256, vault_device_uuid, path_under_brain_folder, present) \
                 VALUES (?1, ?2, 'a.txt', 1)",
                params![hash('a'), device.to_string()],
            )?;
            tx.execute(
                "INSERT INTO archive_location_report \
                 (id, sha256, vault_device_uuid, present, checked_at) VALUES (?1, ?2, ?3, 1, 't')",
                params![format!("ar-{device}"), hash('a'), device.to_string()],
            )?;
        }
        Ok(())
    })
    .expect("seed rows of two devices");

    db.write(|tx| {
        tx.execute(
            "DELETE FROM known_devices WHERE vault_device_uuid = ?1",
            params![other.to_string()],
        )?;
        Ok(())
    })
    .expect("delete the other device");

    for table in ["blob_location_no_sync", "archive_location_report"] {
        let rows_of = |device: Uuid| {
            count(
                &db,
                &format!("SELECT COUNT(*) FROM {table} WHERE vault_device_uuid = '{device}'"),
            )
        };
        assert_eq!(
            rows_of(other),
            0,
            "{table}: the deleted device's rows are gone"
        );
        assert_eq!(rows_of(this), 1, "{table}: this device's rows stay");
    }

    for table in brain_tables().iter().filter(|t| t.ends_with("_no_sync")) {
        let cascades = count(
            &db,
            &format!(
                "SELECT COUNT(*) FROM pragma_foreign_key_list('{table}') \
                 WHERE \"table\" = 'known_devices' AND on_delete = 'CASCADE'"
            ),
        );
        if table == "claim_fts_no_sync" || table == "page_fts_no_sync" {
            assert_eq!(cascades, 0, "a virtual table carries no foreign key");
        } else {
            assert_eq!(cascades, 1, "{table} goes with its device (ADR-0018)");
        }
    }
}
