//! Migration tests for `0074_model_checks` (spec 113, data-model.md): a fresh vault and a vault from
//! before it end with the tracked, device-scoped table of the model checks, one row per device, model
//! and check, with status and failure kind in one tracked verdict column.

// These tests read `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;

use haex_crdt::rusqlite::params;
use haex_crdt::{
    Database, DatabaseConfig, NoopSignatureProvider, SqlCipherKey, StaticMigrationSource,
};

use super::migrations_extensions_tests::{has_hlc_column, unique_indexes};
use super::migrations_tests::{column_names, migration_source_before, open, table_exists};
use crate::chat::model_checks::store::{self, Check, CheckRow, FailureKind, Status, Versions};
use crate::identity::{
    haex_migration_source, installation_id_path, HaexBootstrap, HAEX_TRIGGER_VERSION,
};
use haex_crdt::ScanFilters;

pub(super) fn open_with_trigger_version(
    dir: &Path,
    passphrase: &str,
    create: bool,
    source: Arc<StaticMigrationSource>,
    trigger_version: i32,
) -> Database {
    Database::open(DatabaseConfig {
        path: dir.join("vault.db"),
        key: SqlCipherKey::new(passphrase),
        create_if_missing: create,
        bootstrap: Arc::new(HaexBootstrap::new(installation_id_path(dir))),
        signature_provider: Arc::new(NoopSignatureProvider),
        migration_source: source,
        trigger_version,
        max_transaction_bytes: haex_crdt::MAX_CRDT_TRANSACTION_BYTES,
        max_value_bytes: haex_crdt::MAX_VALUE_BYTES,
    })
    .expect("open the test vault")
}

const MIGRATION: &str = "0074_model_checks";
const TABLE: &str = "model_checks";
/// The columns of data-model.md, without the columns haex-crdt adds.
const COLUMNS: [&str; 11] = [
    "vault_device_uuid",
    "model_id",
    "check_name",
    "verdict",
    "matched_marker",
    "duration_ms",
    "completion_tokens",
    "file_sha256",
    "suite_version",
    "support_version",
    "finished_at",
];

fn assert_schema(db: &Database) {
    assert!(table_exists(db, TABLE), "{TABLE} exists");
    assert!(has_hlc_column(db, TABLE), "{TABLE} is tracked by haex-crdt");
    assert_eq!(
        unique_indexes(db, TABLE),
        0,
        "a UNIQUE constraint would halt the sync"
    );
    let found = column_names(db, TABLE);
    for column in COLUMNS {
        assert!(found.iter().any(|c| c == column), "{TABLE}.{column}");
    }
    let (table, on_delete, from): (String, String, String) = db
        .with_connection(|conn| {
            Ok(conn.query_row(
                "SELECT \"table\", on_delete, \"from\" FROM pragma_foreign_key_list(?1)",
                params![TABLE],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?)
        })
        .expect("the foreign key");
    assert_eq!(
        (table.as_str(), on_delete.as_str(), from.as_str()),
        ("known_devices", "CASCADE", "vault_device_uuid")
    );
    let key: Vec<String> = db
        .with_connection(|conn| {
            let mut stmt =
                conn.prepare("SELECT name FROM pragma_table_info(?1) WHERE pk > 0 ORDER BY pk")?;
            let rows = stmt.query_map(params![TABLE], |r| r.get::<_, String>(0))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .expect("the primary key");
    assert_eq!(key, ["vault_device_uuid", "model_id", "check_name"]);
}

fn own_device(db: &Database) -> String {
    db.with_connection(|conn| {
        Ok(conn.query_row(
            "SELECT vault_device_uuid FROM known_devices \
             WHERE vault_device_uuid != '00000000-0000-0000-0000-000000000000'",
            [],
            |row| row.get(0),
        )?)
    })
    .expect("the own device")
}

fn insert(
    db: &Database,
    device: &str,
    check: &str,
    status: &str,
    kind: Option<&str>,
) -> haex_crdt::Result<usize> {
    let verdict = kind.map_or_else(|| status.to_owned(), |kind| format!("{status}:{kind}"));
    db.with_connection(|conn| {
        Ok(conn.execute(
            "INSERT INTO model_checks \
               (vault_device_uuid, model_id, check_name, verdict, duration_ms, \
                file_sha256, suite_version, support_version, finished_at) \
             VALUES (?1, 'm', ?2, ?3, 10, 'abc', 1, 1, 5)",
            params![device, check, verdict],
        )?)
    })
}

#[tokio::test]
async fn a_fresh_vault_has_the_tracked_device_scoped_table() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "checks-fresh", true, haex_migration_source());
        assert_schema(&db);
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn migration_0074_adds_the_table_to_an_older_vault_once() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "checks-upgrade",
            true,
            migration_source_before(MIGRATION),
        );
        assert!(!table_exists(&db, TABLE));
        drop(db);

        let db = open(dir.path(), "checks-upgrade", false, haex_migration_source());
        assert_schema(&db);
        drop(db);

        // The migration runs once: opening the migrated vault again changes nothing.
        let again = open(dir.path(), "checks-upgrade", false, haex_migration_source());
        assert_schema(&again);
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn a_vault_upgraded_from_trigger_version_46_exports_a_new_check_result() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open_with_trigger_version(
            dir.path(),
            "checks-trigger-upgrade",
            true,
            migration_source_before(MIGRATION),
            46,
        );
        const { assert!(HAEX_TRIGGER_VERSION >= 47) };
        drop(db);

        let db = open(
            dir.path(),
            "checks-trigger-upgrade",
            false,
            haex_migration_source(),
        );
        let own = uuid::Uuid::parse_str(&own_device(&db)).expect("the own device uuid");
        let row = CheckRow {
            model_id: "m".to_owned(),
            check: Check::ToolCall,
            status: Status::Failed,
            failure_kind: Some(FailureKind::NoCall),
            matched_marker: None,
            duration_ms: 10,
            completion_tokens: Some(5),
            file_sha256: "abc".to_owned(),
            versions: Versions {
                suite: 1,
                support: 1,
            },
            finished_at: 5,
        };
        db.write(|tx| store::write_row(tx, own, &row))
            .expect("write through the upgraded CRDT triggers");
        let changes = db
            .scan_table_for_local_changes(TABLE, None, ScanFilters::default())
            .expect("scan changes");
        assert!(!changes.is_empty(), "the upgraded table exports its row");
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn a_device_has_one_row_per_model_and_check_and_another_device_has_its_own() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "checks-rows", true, haex_migration_source());
        let own = own_device(&db);
        db.with_connection(|conn| {
            Ok(conn.execute(
                "INSERT INTO known_devices (installation_uuid, vault_device_uuid, alias, first_seen) \
                 VALUES ('other-installation', 'other-device', 'other', 1)",
                [],
            )?)
        })
        .expect("a second device");

        insert(&db, &own, "tool_call", "passed", None).expect("a passed row");
        assert!(
            insert(&db, &own, "tool_call", "passed", None).is_err(),
            "a second row for the same device, model and check is refused"
        );
        insert(&db, "other-device", "tool_call", "failed", Some("no_call"))
            .expect("the other device keeps a row of its own");
        assert!(
            insert(&db, "no-such-device", "tool_call", "passed", None).is_err(),
            "a row needs a known device"
        );
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn the_status_and_failure_kind_are_stored_as_one_verdict_cell() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(dir.path(), "checks-kinds", true, haex_migration_source());
        let own = own_device(&db);

        insert(&db, &own, "thinking_on", "failed", Some("leaked_thinking")).expect("a failed row");
        let verdict: String = db
            .with_connection(|conn| {
                Ok(conn.query_row(
                    "SELECT verdict FROM model_checks WHERE vault_device_uuid = ?1 AND model_id = 'm'",
                    params![own],
                    |row| row.get(0),
                )?)
            })
            .expect("one verdict cell");
        assert_eq!(verdict, "failed:leaked_thinking");
    })
    .await
    .expect("join");
}
