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
use super::{KindId, Scope};
use crate::error::HaexError;

pub(super) fn count(f: &Fixture, table: &str) -> i64 {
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
pub(super) fn rows_of(f: &Fixture, table: &str) -> String {
    f.db.with_connection(|conn| {
        let mut info = conn.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
        let columns: Vec<String> = info
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        let quoted: Vec<String> = columns.iter().map(|c| format!("quote(\"{c}\")")).collect();
        let sql = format!(
            "SELECT COALESCE(group_concat(row_value, '|'), '') FROM \
             (SELECT {} AS row_value FROM \"{table}\" ORDER BY rowid)",
            quoted.join(" || ',' || ")
        );
        Ok(conn.query_row(&sql, [], |row| row.get(0))?)
    })
    .expect("rows")
}

/// Fills two clearable vault kinds, protected kinds and the shared thumbnails cache.
fn filled() -> Fixture {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 50, "agent");
        insert_rows(conn, "wm_sessions_no_sync", 3, "window");
        conn.execute(
            "INSERT INTO device_keys_no_sync \
             (installation_uuid, device_secret, device_pubkey, endpoint_secret, endpoint_id, created_at) \
             VALUES \
             ('keys-1', randomblob(32), randomblob(32), randomblob(32), randomblob(32), 1), \
             ('keys-2', randomblob(32), randomblob(32), randomblob(32), randomblob(32), 2)",
            [],
        )?;
        conn.execute(
            "INSERT INTO chat_ratchet_sessions_no_sync \
             (installation_uuid, peer_device, session_id, session, peer_identity_key, created_at) \
             VALUES \
             ('install-1', 'peer-1', 'session-1', 'state-1', 'identity-1', 1), \
             ('install-2', 'peer-2', 'session-2', 'state-2', 'identity-2', 2)",
            [],
        )?;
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

fn protected_rows(f: &Fixture) -> Vec<(&'static str, String)> {
    [
        "device_keys_no_sync",
        "chat_ratchet_sessions_no_sync",
        "storage_tests_no_sync",
    ]
    .into_iter()
    .map(|table| (table, rows_of(f, table)))
    .collect()
}

fn assert_protected_rows(f: &Fixture, before: &[(&str, String)]) {
    for (table, rows) in before {
        assert_eq!(&rows_of(f, table), rows, "{table} is unchanged");
    }
}

/// The ids the page's one confirmation names: the clearable kinds with data, the shared ones only when
/// the switch is on.
fn confirmed(f: &Fixture, include_shared: bool) -> Vec<String> {
    list(f)
        .kinds
        .iter()
        .filter(|kind| kind.can_clear && (include_shared || kind.scope == Scope::Vault))
        .map(|kind| kind.id.clone())
        .collect()
}

fn run(f: &Fixture, kind_ids: &[String], include_shared: bool) -> Vec<LocalDataReport> {
    let targets = kinds_to_clear(kind_ids, include_shared);
    tauri::async_runtime::block_on(clear_all(targets, |target| async move {
        clear_kind(
            &ClearEnv::standard(&f.db, &f.roots),
            &target,
            owner_of(target.kind.as_str()),
        )
    }))
}

fn run_all(f: &Fixture, include_shared: bool) -> Vec<LocalDataReport> {
    run(f, &confirmed(f, include_shared), include_shared)
}

fn ids(reports: &[LocalDataReport]) -> Vec<&str> {
    reports.iter().map(|r| r.kind_id.as_str()).collect()
}

#[test]
fn every_clearable_vault_kind_with_data_goes_and_the_rest_stays() {
    let f = filled();
    let protected = protected_rows(&f);
    assert!(protected.iter().all(|(_, rows)| !rows.is_empty()));

    let reports = run_all(&f, false);

    assert_eq!(count(&f, "haex_mcp_agent_log_no_sync"), 0);
    assert_eq!(count(&f, "wm_sessions_no_sync"), 0);
    assert_protected_rows(&f, &protected);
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
    let protected = protected_rows(&f);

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
    assert_protected_rows(&f, &protected);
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
    assert!(
        left.compacted,
        "nothing in the vault file changed: {left:?}"
    );
    assert_eq!(
        left.measurement_error, None,
        "a kind refused before anything ran is measured exactly"
    );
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
    let planned: Vec<KindId> = kinds_to_clear(&confirmed(&f, true), true)
        .into_iter()
        .map(|t| t.kind)
        .collect();
    assert!(planned.iter().all(|k| authorize(k.as_str()).is_ok()));
    assert!(!planned.iter().any(|k| k.as_str() == "storage-tests"));
}

#[test]
fn a_kind_not_named_in_the_confirmation_is_not_deleted() {
    let f = filled();
    let only_windows = vec!["window-session".to_owned()];

    let reports = run(&f, &only_windows, false);

    assert_eq!(ids(&reports), ["window-session"]);
    assert_eq!(count(&f, "wm_sessions_no_sync"), 0);
    assert_eq!(
        count(&f, "haex_mcp_agent_log_no_sync"),
        50,
        "a kind the confirmation did not name keeps its rows"
    );
}

#[test]
fn a_protected_data_refusal_is_reported_as_unchanged() {
    let _f = fixture();
    let targets = kinds_to_clear(&["agent-log".to_owned()], false);

    let reports = tauri::async_runtime::block_on(clear_all(targets, |_target| async {
        Err(HaexError::LocalDataProtected {
            kind_id: "dev-extensions".to_owned(),
        })
    }));

    assert_eq!(reports.len(), 1, "{reports:?}");
    let report = &reports[0];
    assert_eq!(report.freed_bytes, 0);
    assert!(report.compacted, "nothing changed: {report:?}");
    assert_eq!(report.measurement_error, None);
    assert_eq!(report.left.len(), 1, "{report:?}");
    assert_eq!(report.left[0].what, "agent-log");
}

#[test]
fn a_failure_after_the_owner_ran_is_reported_as_unmeasured_and_uncompacted() {
    let _f = fixture();
    let targets = kinds_to_clear(&["agent-log".to_owned()], false);

    let reports = tauri::async_runtime::block_on(clear_all(targets, |_target| async {
        Err(HaexError::Io {
            reason: "injected failure after the owner ran".to_owned(),
        })
    }));

    assert_eq!(reports.len(), 1, "{reports:?}");
    let report = &reports[0];
    assert_eq!(report.freed_bytes, 0);
    assert!(
        !report.compacted,
        "the compaction is unconfirmed after a partial deletion: {report:?}"
    );
    assert!(
        report
            .measurement_error
            .as_deref()
            .is_some_and(|error| error.contains("injected failure after the owner ran")),
        "{report:?}"
    );
    assert_eq!(report.left.len(), 1, "{report:?}");
    assert_eq!(report.left[0].what, "agent-log");
}
