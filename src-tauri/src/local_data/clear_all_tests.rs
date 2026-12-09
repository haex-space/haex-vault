//! Deleting everything that may be deleted (spec 112 T039, US4): every clearable kind with data goes,
//! shared kinds only on request, protected kinds stay byte for byte, and a kind in use is left with
//! its reason while the others are cleared.

// The tests read and fill tables of a migrated vault on its raw connection.
#![allow(clippy::disallowed_methods)]

use super::barrier;
use super::clear::{authorize, clear_kind, ClearEnv};
use super::clear_all::{clear_all, kinds_to_clear};
use super::folders::LocalFolder;
use super::list_tests::{fixture, insert_rows, list, write, Fixture};
use super::owner::owner_of;
use super::report::LocalDataReport;
use super::KindId;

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

/// Every row of a table as text, in key order: equal before and after means not a byte changed.
fn rows_of(f: &Fixture, table: &str) -> String {
    f.db.with_connection(|conn| {
        let mut info = conn.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
        let columns: Vec<String> = info
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        let quoted: Vec<String> = columns.iter().map(|c| format!("quote(\"{c}\")")).collect();
        let sql = format!(
            "SELECT COALESCE(group_concat({}, '|'), '') FROM \"{table}\" ORDER BY rowid",
            quoted.join(" || ',' || ")
        );
        Ok(conn.query_row(&sql, [], |row| row.get(0))?)
    })
    .expect("rows")
}

/// Fills two clearable vault kinds, one protected kind and the shared thumbnails cache.
fn filled() -> Fixture {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 50, "agent");
        insert_rows(conn, "wm_sessions_no_sync", 3, "window");
        insert_rows(conn, "storage_tests_no_sync", 4, "protected");
        Ok(())
    })
    .expect("fill");
    write(
        &LocalFolder::Thumbnails
            .path(&f.roots)
            .expect("thumbnails")
            .join("t.png"),
        4096,
    );
    f
}

fn run_all(f: &Fixture, include_shared: bool) -> Vec<LocalDataReport> {
    let targets = kinds_to_clear(&list(f), include_shared);
    tauri::async_runtime::block_on(clear_all(targets, |target| async move {
        clear_kind(
            &ClearEnv::standard(&f.db, &f.roots),
            &target,
            owner_of(target.kind.as_str()),
        )
    }))
}

fn ids(reports: &[LocalDataReport]) -> Vec<&str> {
    reports.iter().map(|r| r.kind_id.as_str()).collect()
}

#[test]
fn every_clearable_vault_kind_with_data_goes_and_the_rest_stays() {
    let f = filled();
    let protected = rows_of(&f, "storage_tests_no_sync");
    assert!(!protected.is_empty());

    let reports = run_all(&f, false);

    assert_eq!(count(&f, "haex_mcp_agent_log_no_sync"), 0);
    assert_eq!(count(&f, "wm_sessions_no_sync"), 0);
    assert_eq!(
        rows_of(&f, "storage_tests_no_sync"),
        protected,
        "a protected kind is not touched"
    );
    assert!(
        LocalFolder::Thumbnails
            .path(&f.roots)
            .expect("thumbnails")
            .join("t.png")
            .exists(),
        "a shared kind stays unless the call says so"
    );
    assert_eq!(
        ids(&reports),
        ["agent-log", "window-session"],
        "one report per kind that had data, in the order of the registry"
    );
    assert!(reports.iter().all(|r| r.left.is_empty()), "{reports:?}");
}

#[test]
fn shared_kinds_go_only_when_the_call_includes_them() {
    let f = filled();
    let protected = rows_of(&f, "storage_tests_no_sync");

    let reports = run_all(&f, true);

    assert!(
        !LocalFolder::Thumbnails
            .path(&f.roots)
            .expect("thumbnails")
            .join("t.png")
            .exists(),
        "the shared cache is gone"
    );
    assert!(ids(&reports).contains(&"cache"), "{reports:?}");
    assert_eq!(count(&f, "haex_mcp_agent_log_no_sync"), 0);
    assert_eq!(rows_of(&f, "storage_tests_no_sync"), protected);
}

#[test]
fn a_kind_in_use_is_left_with_its_reason_and_the_others_are_cleared() {
    let f = filled();
    let target = authorize("window-session").expect("clearable");
    let _holding = barrier::begin(&target.kind).expect("first");

    let reports = run_all(&f, false);

    let left = reports
        .iter()
        .find(|r| r.kind_id == "window-session")
        .expect("a report for the kind in use");
    assert_eq!(left.freed_bytes, 0);
    assert_eq!(left.left.len(), 1, "{left:?}");
    assert_eq!(left.left[0].what, "window-session");
    assert!(!left.left[0].why.is_empty());
    assert_eq!(
        count(&f, "wm_sessions_no_sync"),
        3,
        "the kind in use is unchanged"
    );
    assert_eq!(count(&f, "haex_mcp_agent_log_no_sync"), 0, "the others go");
}

#[test]
fn nothing_to_delete_gives_no_reports() {
    let f = fixture();
    assert!(run_all(&f, true).is_empty());
}

#[test]
fn only_clearable_kinds_are_planned() {
    let f = filled();
    let planned: Vec<KindId> = kinds_to_clear(&list(&f), true)
        .into_iter()
        .map(|t| t.kind)
        .collect();
    assert!(planned.iter().all(|k| authorize(k.as_str()).is_ok()));
    assert!(!planned.iter().any(|k| k.as_str() == "storage-tests"));
}
