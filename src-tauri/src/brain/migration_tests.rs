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

/// One valid row for every synchronised brain table, in an order that satisfies their foreign keys
/// and insert triggers (the rows of brain-store's `tests/common/synced_rows.rs`). `$A`, `$B` and
/// `$C` stand for hashes and `$DEVICE` for this installation's device. Keys that brain derives from
/// other columns (its T141l) are short literal ids here, as there.
const ROWS: &[(&str, &str, &str)] = &[
    (
        "expert",
        "id, name, domain_description",
        "'e1', 'Physik', 'Mechanik'",
    ),
    ("wiki", "id, expert_id", "'w1', 'e1'"),
    (
        "page",
        "id, origin_id, wiki_id, title, kind",
        "'p1', 'o1', 'w1', 'Pendel', 'concept'",
    ),
    (
        "page",
        "id, origin_id, wiki_id, title, kind",
        "'f1', 'o2', 'w1', 'SI-Einheiten', 'frame'",
    ),
    ("page_link", "id, from_page, to_page", "'pl1', 'p1', 'f1'"),
    (
        "claim",
        "id, origin_id, page_id, class, type, kind, status, evidence_status, fact_release, \
         frame_independent, recheck, derived",
        "'c1', 'o3', 'p1', 'structured', 'measured_value', 'fact', 'integrated', \
         'single_source', 'none', 0, 0, 0",
    ),
    (
        "claim",
        "id, origin_id, page_id, class, type, kind, status, fact_release, frame_independent, \
         recheck, derived",
        "'c2', 'o4', 'p1', 'free_text', 'opinion', 'position', 'integrated', 'none', 1, 0, 1",
    ),
    (
        "claim_revision",
        "id, claim_id, text, duplicate_key, author_kind, author_ref, reason, at",
        "'r1', 'c1', 'Pendel', 'k1', 'user', 'me', 'intake', 't'",
    ),
    (
        "structured_value",
        "id, claim_revision_id, subject, value, scope, qualifiers, polarity, qualification, \
         bound_qualifiers, subject_key",
        "'sv1', 'r1', 's', 'v', 'sc', '[]', 'affirmed', 'q', '[]', 's'",
    ),
    (
        "rendering",
        "id, claim_revision_id, text, language, machine_made",
        "'rd1', 'r1', 'Pendel', 'de', 1",
    ),
    ("blob", "sha256, size", "'$A', 3"),
    (
        "source",
        "id, origin_id, locator, kind, type, license_status",
        "'s1', 'o5', 'file:a.txt', 'primary', 'text_file', 'unknown'",
    ),
    (
        "source",
        "id, origin_id, locator, kind, type, license_status",
        "'s2', 'o6', 'file:b.txt', 'secondary', 'text_file', 'unknown'",
    ),
    (
        "source_version",
        "id, source_id, archive_hash, byte_size, retrieved_at, retrieved_from, acquired_on_device",
        "'v1', 's1', '$A', 3, 't', 'file:a.txt', 'dev'",
    ),
    (
        "source_extraction",
        "id, source_version_id, text_hash, extractor_version, normalizer_version",
        "'x1', 'v1', '$B', 'plain/1', 'norm/1'",
    ),
    (
        "quote",
        "id, source_extraction_id, text, language, span_start, span_end, normalized_start, \
         normalized_end, excerpt_text, excerpt_start, excerpt_end, excerpt_cut, verified_at, \
         verified_on_device, verifier_version",
        "'q1', 'x1', 'abc', 'de', 0, 3, 0, 3, 'abc', 0, 3, 'quote_only', 't', 'dev', 'v'",
    ),
    (
        "quote_check",
        "id, quote_id, checked_at, checked_on_device, outcome, verifier_version",
        "'qc1', 'q1', 't', 'dev', 'unreachable', 'v'",
    ),
    ("claim_quote", "id, claim_id, quote_id", "'cq1', 'c1', 'q1'"),
    (
        "claim_frame",
        "id, claim_id, frame_id, basis",
        "'cf1', 'c1', 'f1', 'inferred'",
    ),
    (
        "claim_derivation",
        "id, claim_id, from_claim_id",
        "'cd1', 'c2', 'c1'",
    ),
    (
        "proposal",
        "id, actor_kind, claim_draft, source_ref, stage, check_results, proposed_at",
        "'pr1', 'user', '{}', '[]', 'proposed', '[]', 't'",
    ),
    (
        "removed_content",
        "id, kind, removed_at, reason",
        "'rm1', 'quote', 't', 'asked'",
    ),
    (
        "removed_content_blob",
        "id, removed_content_id, sha256",
        "'rb1', 'rm1', '$C'",
    ),
    (
        "proposal_payload_removal",
        "id, proposal_id, removed_content_id",
        "'pp1', 'pr1', 'rm1'",
    ),
    (
        "full_copy",
        "id, source_version_id, original_blob, requested_at, made_on_device",
        "'fc1', 'v1', '$A', 't', 'dev'",
    ),
    (
        "full_copy_extraction",
        "id, source_version_id, source_extraction_id, text_blob",
        "'fx1', 'v1', 'x1', '$A'",
    ),
    (
        "credibility_rating",
        "id, source_id, level, reasons, set_by, at",
        "'cr1', 's1', 'high', '[]', 'user', 't'",
    ),
    (
        "relies_on",
        "id, source_id, primary_source_id",
        "'ro1', 's2', 's1'",
    ),
    (
        "archive_location_report",
        "id, sha256, vault_device_uuid, present, checked_at",
        "'ar1', '$A', '$DEVICE', 1, 't'",
    ),
];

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

/// The tables the brain's migrations create, by name.
fn brain_tables() -> Vec<String> {
    let mut tables = Vec::new();
    for migration in brain_store::migrate::shared_migrations().expect("brain migrations") {
        for line in migration.sql.lines() {
            let rest = line
                .strip_prefix("CREATE TABLE ")
                .or_else(|| line.strip_prefix("CREATE VIRTUAL TABLE "));
            if let Some(name) = rest.and_then(|r| r.split_whitespace().next()) {
                tables.push(name.to_owned());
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
        if table == "claim_fts_no_sync" {
            assert_eq!(cascades, 0, "a virtual table carries no foreign key");
        } else {
            assert_eq!(cascades, 1, "{table} goes with its device (ADR-0018)");
        }
    }
}
