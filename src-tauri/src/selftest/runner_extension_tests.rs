//! The suites of an extension inside a run (spec 111 T046, contracts/test-extension.md): they run
//! after the app's own, their results are recorded with the extension as source and counted, what
//! the limits dropped is kept with the run and shown in the report, and a stopped run does not call
//! the extension.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;

use super::extension_suite::{
    CallFailure, ExtensionBackend, ExtensionRef, FailureKind, RawRow, RawRows,
};
use super::guard::RunGuard;
use super::runner::{admit, run, start, RunPlan, Summary};
use super::runner_extensions::ExtensionPlan;
use super::runner_tests::{check, passes, plan, suite, FakeHost};

/// What the fake extension was asked, in order.
#[derive(Debug, Clone, PartialEq)]
enum Asked {
    Call { run_id: String, suite: String },
    Read(String),
    Delete(String),
}

/// An extension whose calls write rows into its buffer: the first call writes the first batch, the
/// second the next, and so on. Deleting empties the buffer.
struct FakeExtension {
    writes: Mutex<VecDeque<Vec<RawRow>>>,
    buffer: Mutex<Vec<RawRow>>,
    omitted: u64,
    call: Result<(), CallFailure>,
    /// How many of the first reads fail.
    failing_reads: Mutex<u32>,
    delete: Result<(), String>,
    asked: Mutex<Vec<Asked>>,
}

impl FakeExtension {
    fn new(rows: Vec<RawRow>) -> Self {
        Self::writing(vec![rows])
    }

    fn writing(writes: Vec<Vec<RawRow>>) -> Self {
        Self {
            writes: Mutex::new(writes.into()),
            buffer: Mutex::new(Vec::new()),
            omitted: 0,
            call: Ok(()),
            failing_reads: Mutex::new(0),
            delete: Ok(()),
            asked: Mutex::new(Vec::new()),
        }
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
}

#[async_trait]
impl ExtensionBackend for FakeExtension {
    async fn call(
        &self,
        run_id: &str,
        suite: &str,
        _deadline: Duration,
    ) -> Result<(), CallFailure> {
        self.asked.lock().unwrap().push(Asked::Call {
            run_id: run_id.to_owned(),
            suite: suite.to_owned(),
        });
        if let Some(rows) = self.writes.lock().unwrap().pop_front() {
            self.buffer.lock().unwrap().extend(rows);
        }
        self.call.clone()
    }

    async fn read_rows(&self, run_id: &str, _limit: usize) -> Result<RawRows, String> {
        self.asked
            .lock()
            .unwrap()
            .push(Asked::Read(run_id.to_owned()));
        let mut failing = self.failing_reads.lock().unwrap();
        if *failing > 0 {
            *failing -= 1;
            return Err("the table is locked".to_owned());
        }
        Ok(RawRows {
            rows: self.buffer.lock().unwrap().clone(),
            omitted: self.omitted,
        })
    }

    async fn delete_rows(&self, run_id: &str) -> Result<(), String> {
        self.asked
            .lock()
            .unwrap()
            .push(Asked::Delete(run_id.to_owned()));
        self.delete.clone()?;
        self.buffer.lock().unwrap().clear();
        Ok(())
    }
}

fn raw(seq: i64, suite: &str, outcome: &str) -> RawRow {
    RawRow {
        seq: Some(seq),
        suite: Some(suite.to_owned()),
        check_id: Some(format!("{suite}.check-{seq}")),
        name: Some(format!("Check {seq}")),
        outcome: Some(outcome.to_owned()),
        duration_ms: Some(5),
        ..RawRow::default()
    }
}

fn extension_plan(backend: Arc<FakeExtension>, suites: &[&str]) -> ExtensionPlan {
    ExtensionPlan {
        extension: ExtensionRef {
            id: "ext-1".to_owned(),
            name: "Self-test".to_owned(),
        },
        suites: suites.iter().map(|s| (*s).to_owned()).collect(),
        backend,
        deadline: Duration::from_secs(30),
    }
}

fn with<'a>(plan: RunPlan<'a>, extensions: &'a [ExtensionPlan]) -> RunPlan<'a> {
    RunPlan { extensions, ..plan }
}

fn summary_of(host: &FakeHost) -> Summary {
    let json = host.end().summary_json.expect("summary");
    serde_json::from_str(&json).expect("summary json")
}

#[tokio::test]
async fn the_suites_of_an_extension_run_after_the_app_and_are_recorded_with_its_id() {
    let host = FakeHost::new();
    let backend = Arc::new(FakeExtension::new(vec![
        raw(1, "files", "passed"),
        raw(2, "files", "failed"),
    ]));
    let extensions = [extension_plan(backend.clone(), &["files"])];
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    let result = start(&host, &RunGuard::new(), with(plan(&suites), &extensions))
        .await
        .expect("run");

    assert_eq!(result.state, "done");
    let rows = host.results();
    assert_eq!(
        rows.iter()
            .map(|r| (r.seq, r.source.as_str(), r.check_id.as_str()))
            .collect::<Vec<_>>(),
        [
            (1, "app", "platform.a"),
            (2, "ext-1", "files.check-1"),
            (3, "ext-1", "files.check-2"),
        ]
    );
    assert_eq!(result.summary.passed, 2);
    assert_eq!(result.summary.failed, 1);
}

#[tokio::test]
async fn each_suite_is_called_once_with_the_run_id_and_its_buffer_is_emptied_after() {
    let host = FakeHost::new();
    let backend = Arc::new(FakeExtension::new(Vec::new()));
    let extensions = [extension_plan(backend.clone(), &["files", "media"])];

    start(&host, &RunGuard::new(), with(plan(&[]), &extensions))
        .await
        .expect("run");

    let call = |suite: &str| Asked::Call {
        run_id: "run-1".to_owned(),
        suite: suite.to_owned(),
    };
    assert_eq!(
        backend.asked(),
        [
            call("files"),
            Asked::Read("run-1".to_owned()),
            Asked::Delete("run-1".to_owned()),
            call("media"),
            Asked::Read("run-1".to_owned()),
            Asked::Delete("run-1".to_owned()),
        ]
    );
}

#[tokio::test]
async fn the_numbering_continues_across_suites_of_the_same_extension() {
    let host = FakeHost::new();
    let backend = Arc::new(FakeExtension::writing(vec![
        vec![raw(1, "files", "passed")],
        vec![raw(2, "media", "passed")],
    ]));
    let extensions = [extension_plan(backend, &["files", "media"])];

    start(&host, &RunGuard::new(), with(plan(&[]), &extensions))
        .await
        .expect("run");

    let rows = host.results();
    assert_eq!(rows.iter().map(|r| r.seq).collect::<Vec<_>>(), [1, 2]);
}

#[tokio::test]
async fn the_row_limit_holds_for_all_suites_of_an_extension_together() {
    let host = FakeHost::new();
    let rows = |suite: &str, seqs: std::ops::Range<i64>| {
        seqs.map(|seq| raw(seq, suite, "passed"))
            .collect::<Vec<_>>()
    };
    let backend = Arc::new(FakeExtension::writing(vec![
        rows("files", 1..301),
        rows("media", 301..601),
    ]));
    let extensions = [extension_plan(backend, &["files", "media"])];

    let result = start(&host, &RunGuard::new(), with(plan(&[]), &extensions))
        .await
        .expect("run");

    assert_eq!(result.summary.passed, 500);
    let dropped = summary_of(&host).dropped.expect("dropped rows");
    assert_eq!(dropped.len(), 1);
    assert_eq!(dropped[0].count, 100);
    assert_eq!(dropped[0].reason, "more than 500 rows");
}

#[tokio::test]
async fn dropped_rows_are_kept_with_the_run() {
    let host = FakeHost::new();
    let mut bad = raw(2, "files", "great");
    bad.name = Some("x".to_owned());
    let backend = Arc::new(FakeExtension::new(vec![raw(1, "files", "passed"), bad]));
    let extensions = [extension_plan(backend, &["files"])];

    start(&host, &RunGuard::new(), with(plan(&[]), &extensions))
        .await
        .expect("run");

    let dropped = summary_of(&host).dropped.expect("dropped rows");
    assert_eq!(dropped.len(), 1);
    assert_eq!(dropped[0].source, "ext-1");
    assert_eq!(dropped[0].count, 1);
    assert_eq!(dropped[0].reason, "unknown outcome");
}

#[tokio::test]
async fn a_run_that_dropped_nothing_stores_no_dropped_rows() {
    let host = FakeHost::new();
    let backend = Arc::new(FakeExtension::new(vec![raw(1, "files", "passed")]));
    let extensions = [extension_plan(backend, &["files"])];

    start(&host, &RunGuard::new(), with(plan(&[]), &extensions))
        .await
        .expect("run");

    assert_eq!(summary_of(&host).dropped, None);
}

#[tokio::test]
async fn a_call_that_fails_is_a_failed_check_and_the_run_goes_on() {
    let host = FakeHost::new();
    let mut backend = FakeExtension::new(Vec::new());
    backend.call = Err(CallFailure {
        kind: FailureKind::NotStarted,
        message: "no frame of the extension could be opened".to_owned(),
    });
    let extensions = [extension_plan(Arc::new(backend), &["files"])];
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    let result = start(&host, &RunGuard::new(), with(plan(&suites), &extensions))
        .await
        .expect("run");

    assert_eq!(result.state, "done");
    assert_eq!(result.summary.passed, 1);
    assert_eq!(result.summary.failed, 1);
    let failed = &host.results()[1];
    assert_eq!(failed.check_id, "files.frame");
    assert_eq!(failed.source, "ext-1");
}

#[tokio::test]
async fn a_stop_request_skips_the_suites_of_an_extension_without_calling_it() {
    let host = FakeHost::new();
    let guard = RunGuard::new();
    let backend = Arc::new(FakeExtension::new(vec![raw(1, "files", "passed")]));
    let extensions = [extension_plan(backend.clone(), &["files", "media"])];
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    let admitted = admit(&host, &guard, "run-1").await.expect("admitted");
    assert!(guard.request_stop());
    let result = run(&host, admitted, with(plan(&suites), &extensions))
        .await
        .expect("run");

    assert_eq!(result.state, "stopped");
    assert!(backend.asked().is_empty(), "{:?}", backend.asked());
    let rows = host.results();
    assert_eq!(
        rows.iter()
            .map(|r| (r.check_id.as_str(), r.outcome.as_str(), r.source.as_str()))
            .collect::<Vec<_>>(),
        [
            ("platform.a", "skipped", "app"),
            ("files.run", "skipped", "ext-1"),
            ("media.run", "skipped", "ext-1"),
        ]
    );
    assert_eq!(result.summary.skipped, 3);
}

#[tokio::test]
async fn developer_mode_off_before_a_suite_stops_the_run_and_the_extension_is_not_called() {
    let host = FakeHost::new();
    // On for the app's check, off when the first suite of the extension is due.
    host.developer_mode.lock().unwrap().extend([true, false]);
    let backend = Arc::new(FakeExtension::new(vec![raw(1, "files", "passed")]));
    let extensions = [extension_plan(backend.clone(), &["files"])];
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    let result = start(&host, &RunGuard::new(), with(plan(&suites), &extensions))
        .await
        .expect("run");

    assert_eq!(result.state, "stopped");
    assert!(backend.asked().is_empty());
    assert_eq!(host.results()[1].outcome, "skipped");
}

#[tokio::test]
async fn the_proof_that_nothing_synced_covers_the_extension_suites_too() {
    let host = FakeHost::new();
    // A cell appears while the extension runs, so the proof after the run fails.
    host.digests
        .lock()
        .unwrap()
        .extend([Some(Vec::new()), Some(vec![[1; 32]])]);
    let backend = Arc::new(FakeExtension::new(vec![raw(1, "files", "passed")]));
    let extensions = [extension_plan(backend, &["files"])];

    start(&host, &RunGuard::new(), with(plan(&[]), &extensions))
        .await
        .expect("run");

    let rows = host.results();
    assert_eq!(rows[0].source, "ext-1");
    assert_eq!(rows[1].check_id, "sync-proof.nothing-synced");
    assert_eq!(rows[1].seq, 2);
}

#[tokio::test]
async fn a_result_that_names_another_suite_than_the_one_called_is_dropped() {
    let host = FakeHost::new();
    let backend = FakeExtension::writing(vec![
        vec![raw(1, "media", "passed")],
        vec![raw(2, "media", "passed")],
    ]);
    let extensions = [extension_plan(Arc::new(backend), &["files", "media"])];

    start(&host, &RunGuard::new(), with(plan(&[]), &extensions))
        .await
        .expect("run");

    // The first call is for `files` and the row names `media`: dropped. The second call is for
    // `media`: kept.
    assert_eq!(host.results().len(), 1);
    let dropped = summary_of(&host).dropped.expect("dropped rows");
    assert_eq!(dropped[0].reason, "unknown suite");
    assert_eq!(dropped[0].count, 1);
}

#[tokio::test]
async fn a_buffer_that_could_not_be_read_stays_for_the_next_suite() {
    let host = FakeHost::new();
    let backend = FakeExtension::new(vec![raw(1, "files", "passed")]);
    *backend.failing_reads.lock().unwrap() = 1;
    let backend = Arc::new(backend);
    let extensions = [extension_plan(backend.clone(), &["files", "media"])];

    start(&host, &RunGuard::new(), with(plan(&[]), &extensions))
        .await
        .expect("run");

    let rows = host.results();
    assert_eq!(
        rows.iter().map(|r| r.check_id.as_str()).collect::<Vec<_>>(),
        ["files.read", "files.check-1"]
    );
    let deletes = backend
        .asked()
        .iter()
        .filter(|a| matches!(a, Asked::Delete(_)))
        .count();
    assert_eq!(deletes, 1);
}

#[tokio::test]
async fn rows_read_again_after_a_failed_delete_are_not_counted_as_dropped() {
    let host = FakeHost::new();
    let mut backend = FakeExtension::new(vec![raw(1, "files", "passed"), raw(2, "files", "great")]);
    backend.delete = Err("the table is locked".to_owned());
    let extensions = [extension_plan(Arc::new(backend), &["files", "media"])];

    let result = start(&host, &RunGuard::new(), with(plan(&[]), &extensions))
        .await
        .expect("run");

    assert_eq!(result.summary.passed, 1);
    let dropped = summary_of(&host).dropped.expect("dropped rows");
    assert_eq!(dropped.len(), 1);
    assert_eq!(
        (dropped[0].reason.as_str(), dropped[0].count),
        ("unknown outcome", 1)
    );
}

#[tokio::test]
async fn a_measurement_of_an_extension_is_judged_on_a_reference_device_only() {
    for (reference_device, outcome) in [(true, "failed"), (false, "measurement")] {
        let host = FakeHost::new();
        let mut slow = raw(1, "files", "measurement");
        slow.value = Some(9500.0);
        slow.unit = Some("ms".to_owned());
        slow.target = Some(2000.0);
        let extensions = [extension_plan(
            Arc::new(FakeExtension::new(vec![slow])),
            &["files"],
        )];
        let mut planned = with(plan(&[]), &extensions);
        planned.reference_device = reference_device;

        start(&host, &RunGuard::new(), planned).await.expect("run");

        let row = &host.results()[0];
        assert_eq!(row.outcome, outcome);
        assert_eq!(row.judged, reference_device);
        assert_eq!(row.value, Some(9500.0));
    }
}

#[path = "runner_fault_tests.rs"]
mod runner_fault_tests;
