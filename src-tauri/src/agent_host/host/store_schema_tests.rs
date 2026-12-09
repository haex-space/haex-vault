//! The tables, journal mode, schema version and skew tolerance of the host store.

use super::*;

#[test]
fn the_tables_of_the_data_model_are_created_and_the_version_is_in_meta() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    assert_eq!(store.schema_version().expect("version"), SCHEMA_VERSION);
    drop(store);

    let raw = Connection::open(dir.path().join("host.db")).expect("open raw");
    for table in TABLE_NAMES {
        let found: i64 = raw
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .expect("count");
        assert_eq!(found, 1, "table {table}");
    }
    for index in ["nonces_expires_at", "outbox_next_try_at"] {
        let found: i64 = raw
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
                [index],
                |row| row.get(0),
            )
            .expect("count");
        assert_eq!(found, 1, "index {index}");
    }
}

#[test]
fn the_file_is_in_wal_mode() {
    let dir = TempDir::new().expect("temp dir");
    drop(open(&dir));
    let raw = Connection::open(dir.path().join("host.db")).expect("open raw");
    let mode: String = raw
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .expect("mode");
    assert_eq!(mode, "wal");
}

#[test]
fn a_store_of_another_schema_version_is_not_opened() {
    let dir = TempDir::new().expect("temp dir");
    drop(open(&dir));
    let raw = Connection::open(dir.path().join("host.db")).expect("open raw");
    raw.execute(
        "UPDATE meta SET value = '99' WHERE key = 'schema_version'",
        [],
    )
    .expect("update");
    drop(raw);
    let reopened = Store::open(&dir.path().join("host.db"), DEFAULT_SKEW_TOLERANCE_MS);
    assert!(matches!(
        reopened,
        Err(StoreError::SchemaVersion { found: 99 })
    ));
}

#[test]
fn the_skew_tolerance_is_written_once_and_another_value_is_rejected() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("host.db");
    let store = Store::open(&path, 30_000).expect("create with 30 s");
    assert_eq!(store.skew_tolerance_ms().expect("tolerance"), 30_000);
    drop(store);

    let larger = Store::open(&path, 10 * 60_000);
    assert!(matches!(
        larger,
        Err(StoreError::SkewTolerance {
            stored: 30_000,
            requested: 600_000
        })
    ));
    let same = Store::open(&path, 30_000).expect("the same value reopens");
    assert_eq!(same.skew_tolerance_ms().expect("tolerance"), 30_000);
}
