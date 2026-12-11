//! Deleting a kind (spec 112 T023, T025, T029): the rows go in one transaction or not at all, the vault
//! file shrinks and nothing of the deleted content stays readable, a kind in use is refused, and too
//! little room skips the compaction but not the deletion.

// The tests read and fill tables of a migrated vault on its raw connection.
#![allow(clippy::disallowed_methods)]

use std::cell::Cell;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;

use haex_crdt::rusqlite::Connection;

use super::barrier;
use super::clear::{authorize, clear_kind, ClearEnv};
use super::clear_tables::{compact, delete_rows, tables_of};
use super::list_tests::{fixture, insert_rows, kind, list, write, Fixture};
use super::owner::{owner_of, Owner};
use super::{KindId, Scope};
use crate::error::HaexError;

fn count(f: &Fixture, table: &str) -> i64 {
    f.db.with_connection(|conn| {
        Ok(
            conn.query_row(&format!("SELECT COUNT(*) FROM \"{table}\""), [], |r| {
                r.get(0)
            })?,
        )
    })
    .expect("count")
}

/// The vault file and its write-ahead log, together.
fn file_bytes(f: &Fixture) -> u64 {
    let db = f.paths.database("list-test");
    let mut wal = db.clone().into_os_string();
    wal.push("-wal");
    fs::metadata(&db).map_or(0, |m| m.len())
        + fs::metadata(std::path::Path::new(&wal)).map_or(0, |m| m.len())
}

fn clear(f: &Fixture, id: &str) -> Result<super::report::LocalDataReport, HaexError> {
    let target = authorize(id).expect("clearable");
    clear_kind(&ClearEnv::standard(&f.db, &f.roots), &target, owner_of(id))
}

struct RegistersAfterOwnerCleanup {
    db: Arc<haex_crdt::Database>,
}

impl Owner for RegistersAfterOwnerCleanup {
    fn before(&self) -> crate::error::Result<()> {
        self.db
            .with_connection(|conn| {
                insert_rows(conn, "dev_extensions_no_sync", 1, "late-registration");
                Ok(())
            })
            .expect("register during cleanup");
        Ok(())
    }

    fn clears_tables(&self) -> bool {
        true
    }
}

#[test]
fn the_generic_clear_does_not_delete_a_registration_created_by_the_owner_cleanup() {
    let f = fixture();
    let owner = RegistersAfterOwnerCleanup {
        db: Arc::clone(&f.db),
    };
    let target = authorize("dev-extensions").expect("clearable");

    clear_kind(&ClearEnv::standard(&f.db, &f.roots), &target, Some(&owner)).expect("clear");

    assert_eq!(
        count(&f, "dev_extensions_no_sync"),
        1,
        "a registration created after owner cleanup begins must not be orphaned"
    );
}

#[test]
fn the_rows_of_a_kind_go_and_the_other_kinds_stay() {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 300, "agent");
        insert_rows(conn, "wm_sessions_no_sync", 1, "window");
        Ok(())
    })
    .expect("fill");
    let before_file = file_bytes(&f);
    let before = list(&f);
    assert!(kind(&before, "agent-log").can_clear);

    let report = clear(&f, "agent-log").expect("clear");

    assert_eq!(count(&f, "haex_mcp_agent_log_no_sync"), 0);
    assert_eq!(
        count(&f, "wm_sessions_no_sync"),
        1,
        "another kind is unchanged"
    );
    assert_eq!(report.kind_id, "agent-log");
    assert_eq!(report.scope, Scope::Vault);
    assert!(report.compacted, "{report:?}");
    assert!(report.left.is_empty(), "{report:?}");
    assert_eq!(report.needs_bytes, None);
    assert!(report.freed_bytes > 0, "{report:?}");
    assert!(
        file_bytes(&f) < before_file,
        "the vault file is smaller after VACUUM"
    );

    let after = list(&f);
    assert!(!kind(&after, "agent-log").can_clear);
    assert!(kind(&after, "agent-log").bytes < kind(&before, "agent-log").bytes);
    assert!(
        before.total_bytes - after.total_bytes >= report.freed_bytes,
        "the total falls by at least what the kind freed (SC-005)"
    );
}

#[test]
fn secure_delete_is_on_after_a_deletion() {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 1, "agent");
        Ok(())
    })
    .expect("fill");

    clear(&f, "agent-log").expect("clear");

    let secure: i64 =
        f.db.with_connection(|conn| Ok(conn.query_row("PRAGMA secure_delete", [], |r| r.get(0))?))
            .expect("pragma");
    assert_eq!(secure, 1);
}

#[test]
fn a_failure_on_the_second_table_leaves_the_first_in_place() {
    let f = fixture();
    let kind_id = KindId::new("sync-history");
    let tables =
        f.db.with_connection(|conn| Ok(tables_of(conn, &kind_id)?))
            .expect("tables");
    assert!(tables.len() >= 2, "{tables:?}");
    f.db.with_connection(|conn| {
        for table in &tables {
            insert_rows(conn, table, 3, "history");
        }
        let last = tables.last().expect("last");
        conn.execute_batch(&format!(
            "CREATE TRIGGER refuse_delete BEFORE DELETE ON \"{last}\" \
             BEGIN SELECT RAISE(ABORT, 'refused'); END;"
        ))?;
        Ok(())
    })
    .expect("prepare");

    let result = clear(&f, "sync-history");

    assert!(result.is_err(), "{result:?}");
    for table in &tables {
        assert_eq!(count(&f, table), 3, "{table} keeps its rows: all or none");
    }
}

/// A plain file with the pages of a deleted row: the marker is found before the deletion and not after.
#[test]
fn deleted_content_is_in_no_byte_of_the_file_or_its_log() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("plain.db");
    let conn = Connection::open(&path).expect("open");
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA secure_delete = ON; \
         CREATE TABLE haex_mcp_agent_log_no_sync (id INTEGER PRIMARY KEY, body TEXT);",
    )
    .expect("schema");
    let marker = "MARKER-7f3a9c-do-not-keep";
    for i in 0..200 {
        conn.execute(
            "INSERT INTO haex_mcp_agent_log_no_sync (body) VALUES (?1)",
            [format!("{marker}-{i}")],
        )
        .expect("insert");
    }
    let bytes_of = |suffix: &str| {
        let mut file = path.clone().into_os_string();
        file.push(suffix);
        fs::read(std::path::Path::new(&file)).unwrap_or_default()
    };
    let found = |needle: &str| {
        let hay = [bytes_of(""), bytes_of("-wal")].concat();
        hay.windows(needle.len()).any(|w| w == needle.as_bytes())
    };
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .expect("fold the rows into the file");
    assert!(
        found(marker),
        "the same search finds the marker before the deletion"
    );

    delete_rows(&conn, &["haex_mcp_agent_log_no_sync".to_owned()]).expect("delete");
    let out = compact(
        &conn,
        10_000_000,
        None,
        &super::clear_tables::checkpoint_truncate,
        &|_| {},
    );

    assert!(out.compacted, "{out:?}");
    assert!(
        !found(marker),
        "no byte search of the file and its -wal finds it"
    );
}

#[test]
fn a_checkpoint_that_stays_busy_is_reported_and_not_called_compacted() {
    let conn = Connection::open_in_memory().expect("open");
    let waits = Cell::new(0);

    let out = compact(&conn, 0, None, &|_| Ok(true), &|_: Duration| {
        waits.set(waits.get() + 1);
    });

    assert!(!out.compacted);
    assert_eq!(waits.get(), 3, "the checkpoint is retried three times");
    assert_eq!(out.left.len(), 1, "{out:?}");
    assert_eq!(out.left[0].what, "write-ahead log");
    assert!(out.left[0].why.contains("old pages may remain"));
}

#[test]
fn with_too_little_room_the_rows_go_and_the_compaction_is_skipped() {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 200, "agent");
        Ok(())
    })
    .expect("fill");
    let target = authorize("agent-log").expect("clearable");
    let env = ClearEnv {
        free_space: &|_| Some(0),
        ..ClearEnv::standard(&f.db, &f.roots)
    };

    let report = clear_kind(&env, &target, None).expect("clear");

    assert_eq!(
        count(&f, "haex_mcp_agent_log_no_sync"),
        0,
        "the rows are deleted"
    );
    assert!(!report.compacted);
    assert!(
        report.needs_bytes.is_some_and(|needs| needs > 0),
        "{report:?}"
    );
    assert_eq!(count(&f, "wm_sessions_no_sync"), 0, "and the file opens");
}

struct InUse;

impl Owner for InUse {
    fn busy(&self) -> Option<String> {
        Some("a download runs".to_owned())
    }
}

#[test]
fn a_kind_in_use_is_refused_and_nothing_changes() {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 3, "agent");
        Ok(())
    })
    .expect("fill");
    let target = authorize("agent-log").expect("clearable");

    let started = std::time::Instant::now();
    let result = clear_kind(&ClearEnv::standard(&f.db, &f.roots), &target, Some(&InUse));

    assert!(
        matches!(&result, Err(HaexError::LocalDataBusy { kind_id, reason })
            if kind_id == "agent-log" && reason == "a download runs"),
        "{result:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "the command does not wait"
    );
    assert_eq!(count(&f, "haex_mcp_agent_log_no_sync"), 3);
}

#[test]
fn a_kind_that_is_already_being_deleted_is_busy() {
    let f = fixture();
    let target = authorize("window-session").expect("clearable");
    let _holding = barrier::begin(&target.kind).expect("first");

    let result = clear_kind(&ClearEnv::standard(&f.db, &f.roots), &target, None);

    assert!(
        matches!(result, Err(HaexError::LocalDataBusy { .. })),
        "{result:?}"
    );
    assert!(!barrier::writers_allowed(&target.kind));
}

#[test]
fn models_are_refused_until_downloads_have_an_owner() {
    let f = fixture();
    let models = super::folders::LocalFolder::Models
        .path(&f.roots)
        .expect("models");
    write(&models.join("a.gguf"), 5_000);
    write(&models.join("sub").join("b.gguf"), 2_000);

    let result = clear(&f, "models");

    assert!(
        matches!(result, Err(HaexError::LocalDataBusy { .. })),
        "{result:?}"
    );
    assert!(models.join("a.gguf").exists());
    assert!(!super::clear_folders::hidden_name(&models).exists());
}

#[test]
fn development_extensions_are_refused_until_their_unload_owner_is_connected() {
    let f = fixture();

    let result = clear(&f, "dev-extensions");

    assert!(
        matches!(result, Err(HaexError::LocalDataBusy { .. })),
        "{result:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_failed_folder_removal_does_not_count_staged_bytes_as_freed() {
    struct Unlock(std::path::PathBuf);
    impl Drop for Unlock {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }

    let f = fixture();
    let folder = super::folders::LocalFolder::Thumbnails
        .path(&f.roots)
        .expect("cache folder");
    let nested = folder.join("locked");
    write(&nested.join("file.bin"), 7_000);
    fs::set_permissions(&nested, fs::Permissions::from_mode(0o555)).expect("lock");
    let _unlock = Unlock(nested.clone());
    if fs::write(nested.join("probe"), b"x").is_ok() {
        return;
    }

    let report = clear(&f, "cache").expect("clear attempt is reported");

    assert_eq!(report.freed_bytes, 0, "staged bytes remain: {report:?}");
    assert!(!report.left.is_empty(), "the failed removal is explained");
    assert!(
        super::clear_folders::hidden_name(&folder)
            .join("locked/file.bin")
            .exists(),
        "the undeleted bytes remain staged"
    );
}

#[test]
fn a_post_delete_size_error_returns_a_partial_report() {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 3, "agent");
        Ok(())
    })
    .expect("fill");
    let target = authorize("agent-log").expect("clearable");
    let calls = Cell::new(0);
    let table_bytes = |db: &haex_crdt::Database, tables: &[String]| {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            Err(HaexError::Io {
                reason: "injected after-delete sizing failure".to_owned(),
            })
        } else {
            let _ = (db, tables);
            Ok(1_000)
        }
    };
    let env = ClearEnv {
        table_bytes: &table_bytes,
        ..ClearEnv::standard(&f.db, &f.roots)
    };

    let report = clear_kind(&env, &target, None).expect("deletion completed");

    assert_eq!(count(&f, "haex_mcp_agent_log_no_sync"), 0);
    assert!(report
        .measurement_error
        .as_deref()
        .is_some_and(|error| error.contains("injected after-delete sizing failure")));
}
