//! Migration tests for `0074_model_checks` (spec 113, data-model.md): a fresh vault ends with the
//! tracked, device-scoped table of the model checks, one row per device, model and check, with
//! status and failure kind in one tracked verdict column.
//!
//! The upgrade from the schema before it is no longer tested: haex-crdt 0.6 does not open a vault
//! built from a truncated migration set (spec 118).

// These tests read `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use haex_crdt::rusqlite::params;
use haex_crdt::Database;

use super::migrations_extensions_tests::{has_hlc_column, unique_indexes};
use super::migrations_tests::{column_names, open, table_exists};
use crate::identity::haex_migration_source;
use crate::sync::row_ids::row_id_sql;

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
    // 0076 keys the table by the derived id of device, model and check, which stay UNIQUE: two
    // devices give the same row the same id, so it never conflicts (spec 118).
    assert_eq!(
        unique_indexes(db, TABLE),
        1,
        "only the natural key behind the derived id is UNIQUE"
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
    // 0076 keys the table by the derived id of device, model and check (spec 118).
    assert_eq!(key, ["id"]);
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
            concat!(
                "INSERT INTO model_checks \
                   (id, vault_device_uuid, model_id, check_name, verdict, duration_ms, \
                    file_sha256, suite_version, support_version, finished_at) VALUES (",
                row_id_sql!("model_checks", "?1, 'm', ?2"),
                ", ?1, 'm', ?2, ?3, 10, 'abc', 1, 1, 5)"
            ),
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
