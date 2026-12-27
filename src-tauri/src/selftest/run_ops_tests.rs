//! Tests of what the commands of the developer page do (spec 111 T033): the suites they list, how a
//! start is admitted, how a run is deleted and how a report is saved.

use std::sync::Arc;
use std::time::Duration;

use super::guard::RunGuard;
use super::report::Environment;
use super::run_ops::{
    begin_run, delete_run, read_report, save_report, select, suite_infos, Chosen,
};
use super::runner::RunHost;
use super::runner_tests::{check, suite, FakeHost, Told};
use super::store::{insert_result, insert_run, list_runs, read_results, NewRun, ResultRow};
use super::suite::{CheckFuture, Outcome, Progress, Suite};
use super::test_support::turn_async;
use crate::error::HaexError;
use crate::instances::vault_paths::VaultPaths;
use crate::local_data::clear::ClearEnv;
use crate::local_data::folders::Roots;
use crate::passwords::test_support::open_test_vault;
use crate::storage::query::Query;
use crate::vault_gate::{VaultDb, VaultGate};

fn passes(_: Progress) -> CheckFuture {
    Box::pin(async { Outcome::Passed })
}

fn two_suites() -> Vec<Suite> {
    vec![
        suite("files", vec![check("files.a", &[], passes)]),
        suite(
            "media",
            vec![
                check("media.a", &[], passes),
                check("media.b", &["media.a"], passes),
            ],
        ),
    ]
}

#[test]
fn the_suites_are_listed_with_their_checks_and_dependencies() {
    let infos = suite_infos(&two_suites());
    assert_eq!(infos.len(), 2);
    assert_eq!(infos[1].id, "media");
    let ids: Vec<&str> = infos[1]
        .checks
        .iter()
        .map(|check| check.id.as_str())
        .collect();
    assert_eq!(ids, ["media.a", "media.b"]);
    assert_eq!(infos[1].checks[1].depends_on, ["media.a"]);
}

#[test]
fn the_selection_keeps_the_order_of_the_app_and_refuses_an_unknown_or_empty_one() {
    let chosen = select(two_suites(), &["media".to_owned(), "files".to_owned()]).expect("chosen");
    let ids: Vec<&str> = chosen.iter().map(|suite| suite.id).collect();
    assert_eq!(ids, ["files", "media"]);
    let only = select(two_suites(), &["media".to_owned()]).expect("chosen");
    assert_eq!(only.len(), 1);
    assert!(select(two_suites(), &["nope".to_owned()]).is_err());
    assert!(select(two_suites(), &[]).is_err());
}

#[tokio::test]
async fn a_refused_start_returns_the_reason_at_once_and_writes_no_row() {
    static GUARD: RunGuard = RunGuard::new();
    let mut host = FakeHost::new();
    host.eligibility =
        super::eligibility::Eligibility::Refused(super::eligibility::Refusal::DeveloperModeOff);
    let host: Arc<dyn RunHost> = Arc::new(host);

    let refused = begin_run(
        host,
        &GUARD,
        "run-1",
        "custom",
        false,
        Chosen {
            suites: two_suites(),
            extensions: Vec::new(),
        },
        || {},
    )
    .await;

    assert!(refused.is_err());
    assert!(GUARD.active().is_none(), "a refusal holds no guard");
}

#[tokio::test]
async fn a_vault_that_cannot_be_scanned_refuses_the_start_through_the_command_path() {
    static GUARD: RunGuard = RunGuard::new();
    let host = FakeHost::new();
    host.digests.lock().unwrap().push_back(None);
    let host = Arc::new(host);
    let as_host: Arc<dyn RunHost> = host.clone();

    let refused = begin_run(
        as_host,
        &GUARD,
        "run-1",
        "custom",
        false,
        Chosen {
            suites: two_suites(),
            extensions: Vec::new(),
        },
        || panic!("no run was started"),
    )
    .await;

    assert!(
        refused.is_err(),
        "the refusal comes back from the start, not from a task that nobody waits for"
    );
    assert!(host.told().is_empty(), "no run row, no result, no event");
    assert!(GUARD.active().is_none(), "a refusal holds no guard");
}

#[tokio::test]
async fn an_admitted_start_returns_before_the_run_ends_and_the_run_goes_on_in_the_background() {
    static GUARD: RunGuard = RunGuard::new();
    let host = Arc::new(FakeHost::new());
    let (done, finished) = tokio::sync::oneshot::channel();

    begin_run(
        host.clone(),
        &GUARD,
        "run-1",
        "custom",
        false,
        Chosen {
            suites: two_suites(),
            extensions: Vec::new(),
        },
        move || {
            let _ = done.send(());
        },
    )
    .await
    .expect("admitted");

    tokio::time::timeout(Duration::from_secs(5), finished)
        .await
        .expect("the run ended")
        .expect("told");
    let told = host.told();
    assert!(matches!(told.first(), Some(Told::Begin(id)) if id == "run-1"));
    assert!(matches!(told.last(), Some(Told::Finish(end)) if end.state == "done"));
    assert!(GUARD.active().is_none(), "the guard is given back");
}

fn vault() -> (tempfile::TempDir, VaultDb) {
    let (dir, db) = open_test_vault();
    (dir, VaultGate::new().vault_db(Arc::new(db)).unwrap())
}

fn roots(dir: &std::path::Path) -> Roots {
    Roots {
        vaults: VaultPaths::new(dir.join("data")),
        app_cache: dir.join("cache"),
        vault: Some("test".to_owned()),
    }
}

fn row(seq: i64) -> ResultRow {
    ResultRow {
        seq,
        suite: "files".to_owned(),
        check_id: format!("files.c{seq}"),
        name: format!("Check {seq}"),
        outcome: "passed".to_owned(),
        duration_ms: 3,
        detail: Some("x".repeat(600)),
        tried: None,
        value: None,
        unit: None,
        target: None,
        judged: false,
        source: "app".to_owned(),
    }
}

fn put_run(vault: &VaultDb, id: &str, at: i64, results: i64) {
    let new = NewRun {
        run_id: id.to_owned(),
        started_at_ms: at,
        vault_kind: "custom".to_owned(),
    };
    let id = id.to_owned();
    vault
        .write_blocking(move |tx| {
            insert_run(tx, &new)?;
            for seq in 1..=results {
                insert_result(tx, &id, &row(seq))?;
            }
            Ok(())
        })
        .expect("write run");
}

fn log_rows(vault: &VaultDb) -> i64 {
    vault
        .read_blocking(|q| {
            Ok(q.query_row(
                "SELECT COUNT(*) FROM haex_diagnostic_log_no_sync",
                haex_crdt::rusqlite::params![],
                |r| r.get::<_, i64>(0),
            )?
            .unwrap_or(0))
        })
        .expect("count")
}

#[tokio::test]
async fn a_deleted_run_and_its_results_are_gone_the_others_stay_and_the_log_is_untouched() {
    let _turn = turn_async().await;
    let (dir, vault) = vault();
    put_run(&vault, "gone", 100, 200);
    put_run(&vault, "kept", 200, 2);
    let log_before = log_rows(&vault);
    let roots = roots(dir.path());
    let guard = RunGuard::new();

    let report =
        delete_run(&ClearEnv::standard(&vault, &roots), &guard, "gone", None).expect("deleted");

    assert_eq!(report.kind_id, "self-test");
    assert!(report.left.is_empty(), "{report:?}");
    let (runs, gone, kept) = vault
        .read_blocking(|q| {
            Ok((
                list_runs(q)?,
                read_results(q, "gone")?,
                read_results(q, "kept")?,
            ))
        })
        .expect("read");
    let ids: Vec<&str> = runs.iter().map(|run| run.run_id.as_str()).collect();
    assert_eq!(ids, ["kept"]);
    assert!(gone.is_empty());
    assert_eq!(kept.len(), 2);
    assert_eq!(
        log_rows(&vault),
        log_before,
        "deleting results leaves the diagnostic log alone"
    );
}

#[tokio::test]
async fn a_run_cannot_be_deleted_while_a_run_is_active() {
    let _turn = turn_async().await;
    let (dir, vault) = vault();
    put_run(&vault, "r1", 100, 1);
    let roots = roots(dir.path());
    let guard = RunGuard::new();
    let _running = guard.begin("r2").expect("a run");

    let refused = delete_run(&ClearEnv::standard(&vault, &roots), &guard, "r1", None);

    assert!(
        matches!(refused, Err(HaexError::LocalDataBusy { .. })),
        "{refused:?}"
    );
    assert_eq!(vault.read_blocking(|q| list_runs(q)).unwrap().len(), 1);
}

fn environment() -> Environment {
    Environment {
        os: "linux".to_owned(),
        os_version: "6".to_owned(),
        arch: "x86_64".to_owned(),
        web_view: "WebKitGTK".to_owned(),
        web_view_version: "2".to_owned(),
        app_version: "3".to_owned(),
        device_model: None,
        memory_bytes: 1,
        free_bytes: 2,
        reference_device: false,
    }
}

fn ended(vault: &VaultDb, id: &str) {
    let id = id.to_owned();
    vault
        .write_blocking(move |tx| {
            super::store::finish_run(
                tx,
                &id,
                &super::store::RunEnd {
                    ended_at_ms: 500,
                    state: "done".to_owned(),
                    summary_json: None,
                    environment_json: None,
                },
            )
        })
        .expect("finish");
}

#[tokio::test]
async fn a_report_is_read_from_the_stored_run_and_an_unknown_or_running_run_has_none() {
    let _turn = turn_async().await;
    let (dir, vault) = vault();
    put_run(&vault, "r1", 100, 3);
    put_run(&vault, "r2", 200, 0);
    ended(&vault, "r1");
    let logs = dir.path().join("logs");

    let report = read_report(&vault, &logs, "r1", &environment())
        .await
        .expect("report");
    assert_eq!(report.results.len(), 3);
    assert_eq!(
        report.summary.passed, 3,
        "counted from the results when none was stored"
    );
    assert!(read_report(&vault, &logs, "nope", &environment())
        .await
        .is_err());
    assert!(
        read_report(&vault, &logs, "r2", &environment())
            .await
            .is_err(),
        "still running"
    );
}

#[tokio::test]
async fn saving_writes_the_json_and_the_text_and_names_the_json() {
    let _turn = turn_async().await;
    let (dir, vault) = vault();
    put_run(&vault, "r1", 100, 1);
    ended(&vault, "r1");
    let report = read_report(&vault, &dir.path().join("logs"), "r1", &environment())
        .await
        .expect("report");
    let folder = dir.path().join("selftest");

    let path = save_report(&folder, &report).expect("saved");

    assert_eq!(path, folder.join("r1.json"));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("json")).expect("parse");
    assert_eq!(json["runId"], "r1");
    let text = std::fs::read_to_string(folder.join("r1.txt")).expect("text");
    assert!(text.contains("Environment") && text.contains("Check 1"));
}

/// The report names the extension that delivered a result (contracts/report-schema.md); a result of
/// the app and one of an extension that is no longer installed carry no name.
#[tokio::test]
async fn a_report_names_the_extension_that_delivered_a_result() {
    let _turn = turn_async().await;
    let (dir, vault) = vault();
    let device = vault
        .read_blocking(|q| crate::storage::known_devices::list_devices(q))
        .expect("devices")[0]
        .vault_device_uuid;
    let extension = crate::extensions::registry::install::install(
        &vault,
        super::bundle::BUNDLE,
        Vec::new(),
        false,
        device,
        1_000,
    )
    .expect("install")
    .ids
    .extension_id;
    let gone = uuid::Uuid::new_v4();
    put_run(&vault, "r1", 100, 1);
    vault
        .write_blocking(move |tx| {
            for (seq, source) in [(2, extension), (3, gone)] {
                let delivered = ResultRow {
                    source: source.to_string(),
                    ..row(seq)
                };
                insert_result(tx, "r1", &delivered)?;
            }
            Ok(())
        })
        .expect("results");
    ended(&vault, "r1");

    let report = read_report(&vault, &dir.path().join("logs"), "r1", &environment())
        .await
        .expect("report");

    let names: Vec<_> = report
        .results
        .iter()
        .map(|result| result.source_name.as_deref())
        .collect();
    assert_eq!(names, [None, Some("Self-test"), None]);
}
