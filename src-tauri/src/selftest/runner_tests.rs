//! Tests of the run engine (spec 111 T020): order, dependencies, deadlines, developer mode between
//! checks, one run at a time, and what is recorded as it arrives.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;

use super::eligibility::{Eligibility, Refusal};
use super::guard::{RunGuard, Running};
use super::runner::{admit, run, start, RunHost, RunPlan};
use super::store::{NewRun, ResultRow, RunEnd};
use super::suite::{Check, CheckFuture, Outcome, Progress, Suite};
use super::sync_digest::SyncDigest;
use crate::error::Result;

/// What a [`FakeHost`] was told, in order.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Told {
    Begin(String),
    Record(ResultRow),
    Finish(RunEnd),
}

pub(super) struct FakeHost {
    pub eligibility: Eligibility,
    /// The answers of `developer_mode`, one per call; `true` once they run out.
    pub developer_mode: Mutex<VecDeque<bool>>,
    pub told: Mutex<Vec<Told>>,
    /// The answers of `sync_digest`, one per call; the same digest once they run out. `None` is a
    /// digest that cannot be read.
    pub digests: Mutex<VecDeque<Option<Vec<[u8; 32]>>>>,
}

impl FakeHost {
    pub fn new() -> Self {
        Self {
            eligibility: Eligibility::Declared,
            developer_mode: Mutex::new(VecDeque::new()),
            told: Mutex::new(Vec::new()),
            digests: Mutex::new(VecDeque::new()),
        }
    }

    pub fn told(&self) -> Vec<Told> {
        self.told.lock().unwrap().clone()
    }

    pub fn results(&self) -> Vec<ResultRow> {
        self.told()
            .into_iter()
            .filter_map(|t| match t {
                Told::Record(row) => Some(row),
                _ => None,
            })
            .collect()
    }

    pub fn end(&self) -> RunEnd {
        self.told()
            .into_iter()
            .find_map(|t| match t {
                Told::Finish(end) => Some(end),
                _ => None,
            })
            .expect("the run was finished")
    }
}

#[async_trait]
impl RunHost for FakeHost {
    async fn developer_mode(&self) -> bool {
        self.developer_mode
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(true)
    }
    async fn eligibility(&self) -> Result<Eligibility> {
        Ok(self.eligibility)
    }
    async fn sync_digest(&self) -> Result<SyncDigest> {
        match self.digests.lock().unwrap().pop_front() {
            Some(None) => Err(crate::error::HaexError::InvalidInput {
                reason: "the vault cannot be scanned".to_owned(),
            }),
            Some(Some(cells)) => Ok(SyncDigest::from_cells(
                cells.into_iter().map(|cell| (cell, "notes".to_owned())),
            )),
            None => Ok(SyncDigest::default()),
        }
    }
    async fn begin(&self, run: &NewRun) -> Result<()> {
        self.told
            .lock()
            .unwrap()
            .push(Told::Begin(run.run_id.clone()));
        Ok(())
    }
    async fn record(&self, _run_id: &str, row: &ResultRow) -> Result<()> {
        self.told.lock().unwrap().push(Told::Record(row.clone()));
        Ok(())
    }
    async fn finish(&self, _run_id: &str, end: &RunEnd, _running: Running<'_>) -> Result<()> {
        self.told.lock().unwrap().push(Told::Finish(end.clone()));
        Ok(())
    }
}

pub(super) fn passes(_: Progress) -> CheckFuture {
    Box::pin(async { Outcome::Passed })
}

fn fails(_: Progress) -> CheckFuture {
    Box::pin(async {
        Outcome::Failed {
            tried: "opened the file".into(),
            seen: "it was empty".into(),
        }
    })
}

fn not_here(_: Progress) -> CheckFuture {
    Box::pin(async {
        Outcome::NotApplicable {
            reason: "no camera".into(),
        }
    })
}

fn stalls(progress: Progress) -> CheckFuture {
    Box::pin(async move {
        progress.step("reading at offset 4096");
        tokio::time::sleep(Duration::from_secs(3600)).await;
        Outcome::Passed
    })
}

pub(super) fn check(
    id: &'static str,
    depends_on: &'static [&'static str],
    run: fn(Progress) -> CheckFuture,
) -> Check {
    Check {
        id,
        name: id,
        depends_on,
        deadline: Duration::from_secs(5),
        run: Box::new(run),
    }
}

pub(super) fn suite(id: &'static str, checks: Vec<Check>) -> Suite {
    Suite { id, checks }
}

pub(super) fn plan<'a>(suites: &'a [Suite]) -> RunPlan<'a> {
    RunPlan {
        run_id: "run-1".to_owned(),
        vault_kind: "custom".to_owned(),
        suites,
        reference_device: false,
        extensions: &[],
    }
}

pub(super) fn outcomes(host: &FakeHost) -> Vec<(String, String)> {
    host.results()
        .into_iter()
        .map(|r| (r.check_id, r.outcome))
        .collect()
}

#[tokio::test]
async fn checks_run_in_order_and_each_result_is_recorded_as_it_arrives() {
    let host = FakeHost::new();
    let suites = [
        suite("platform", vec![check("platform.a", &[], passes)]),
        suite("files", vec![check("files.b", &[], passes)]),
    ];

    let result = start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    assert_eq!(result.state, "done");
    let rows = host.results();
    assert_eq!(
        rows.iter()
            .map(|r| (r.seq, r.check_id.as_str()))
            .collect::<Vec<_>>(),
        [(1, "platform.a"), (2, "files.b")]
    );
    assert_eq!(rows[0].suite, "platform");
    assert_eq!(rows[0].source, "app");
    // The run is written before its first result and finished after its last.
    let told = host.told();
    assert_eq!(told.first(), Some(&Told::Begin("run-1".to_owned())));
    assert!(matches!(told.last(), Some(Told::Finish(_))));
}

#[tokio::test]
async fn a_failed_check_skips_its_dependants_and_the_others_still_run() {
    let host = FakeHost::new();
    let suites = [suite(
        "platform",
        vec![
            check("platform.base", &[], fails),
            check("platform.child", &["platform.base"], passes),
            check("platform.grandchild", &["platform.child"], passes),
            check("platform.other", &[], passes),
        ],
    )];

    start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    let rows = host.results();
    let by_id = |id: &str| rows.iter().find(|r| r.check_id == id).expect(id);
    assert_eq!(by_id("platform.base").outcome, "failed");
    assert_eq!(
        by_id("platform.base").tried.as_deref(),
        Some("opened the file")
    );
    assert_eq!(
        by_id("platform.base").detail.as_deref(),
        Some("it was empty")
    );
    let child = by_id("platform.child");
    assert_eq!(child.outcome, "skipped");
    assert!(child.detail.as_deref().unwrap().contains("platform.base"));
    let grandchild = by_id("platform.grandchild");
    assert_eq!(grandchild.outcome, "skipped");
    assert!(grandchild
        .detail
        .as_deref()
        .unwrap()
        .contains("platform.child"));
    assert_eq!(by_id("platform.other").outcome, "passed");
}

#[tokio::test]
async fn a_check_that_does_not_apply_gives_its_reason() {
    let host = FakeHost::new();
    let suites = [suite(
        "platform",
        vec![check("platform.cam", &[], not_here)],
    )];

    start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    let row = &host.results()[0];
    assert_eq!(row.outcome, "not_applicable");
    assert_eq!(row.detail.as_deref(), Some("no camera"));
}

#[tokio::test(start_paused = true)]
async fn a_stalled_check_fails_at_its_deadline_and_says_where_it_stopped() {
    let host = FakeHost::new();
    let suites = [suite(
        "files",
        vec![
            check("files.stall", &[], stalls),
            check("files.after", &[], passes),
        ],
    )];

    start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    let rows = host.results();
    assert_eq!(rows[0].outcome, "failed");
    let seen = rows[0].detail.as_deref().unwrap();
    assert!(seen.contains("5000 ms"), "{seen}");
    assert!(seen.contains("reading at offset 4096"), "{seen}");
    assert_eq!(rows[1].outcome, "passed", "the run goes on");
}

#[tokio::test]
async fn developer_mode_off_between_checks_stops_the_run_with_a_note() {
    let host = FakeHost::new();
    // Allowed for the first check, off before the second.
    *host.developer_mode.lock().unwrap() = VecDeque::from([true, false]);
    let suites = [suite(
        "platform",
        vec![
            check("platform.a", &[], passes),
            check("platform.b", &[], passes),
            check("platform.c", &[], passes),
        ],
    )];

    let result = start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    assert_eq!(result.state, "stopped");
    assert_eq!(
        outcomes(&host),
        [
            ("platform.a".to_owned(), "passed".to_owned()),
            ("platform.b".to_owned(), "skipped".to_owned()),
            ("platform.c".to_owned(), "skipped".to_owned()),
        ]
    );
    let end = host.end();
    assert_eq!(end.state, "stopped");
    assert!(end.summary_json.unwrap().contains("developer mode"));
}

#[tokio::test]
async fn a_second_start_is_refused_while_a_run_holds_the_guard() {
    let host = FakeHost::new();
    let guard = RunGuard::new();
    let _running = guard.begin("other-run").expect("the first run");
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    let refused = start(&host, &guard, plan(&suites))
        .await
        .expect_err("refused");

    assert!(refused.to_string().contains("other-run"), "{refused}");
    assert!(host.told().is_empty(), "a refused start writes nothing");
}

#[tokio::test]
async fn a_vault_that_is_not_a_test_vault_is_refused_before_anything_is_written() {
    let mut host = FakeHost::new();
    host.eligibility = Eligibility::Refused(Refusal::NotATestVault);
    let guard = RunGuard::new();
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    assert!(start(&host, &guard, plan(&suites)).await.is_err());

    assert!(host.told().is_empty());
    assert_eq!(guard.active(), None);
}

#[tokio::test]
async fn the_guard_is_free_again_after_the_run() {
    let host = FakeHost::new();
    let guard = RunGuard::new();
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    start(&host, &guard, plan(&suites)).await.expect("run");

    assert_eq!(guard.active(), None);
}

#[tokio::test]
async fn the_summary_counts_every_outcome() {
    let host = FakeHost::new();
    let suites = [suite(
        "platform",
        vec![
            check("platform.a", &[], passes),
            check("platform.b", &[], fails),
            check("platform.c", &["platform.b"], passes),
            check("platform.d", &[], not_here),
        ],
    )];

    let result = start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    let summary = result.summary;
    assert_eq!(
        (
            summary.passed,
            summary.failed,
            summary.skipped,
            summary.not_applicable,
            summary.measurements
        ),
        (1, 1, 1, 1, 0)
    );
    let json = host.end().summary_json.expect("summary stored");
    assert!(json.contains("\"notApplicable\":1"), "{json}");
}

#[tokio::test]
async fn a_stop_request_ends_the_run_at_the_next_check_with_a_note() {
    let host = FakeHost::new();
    let guard = RunGuard::new();
    let suites = [suite(
        "platform",
        vec![
            check("platform.a", &[], passes),
            check("platform.b", &[], passes),
        ],
    )];
    let running = admit(&host, &guard, "run-1").await.expect("admitted");
    // The person presses stop while the first check runs.
    assert!(guard.request_stop());

    let result = run(&host, running, plan(&suites)).await.expect("run");

    assert_eq!(result.state, "stopped");
    assert_eq!(
        outcomes(&host),
        [
            ("platform.a".to_owned(), "skipped".to_owned()),
            ("platform.b".to_owned(), "skipped".to_owned()),
        ]
    );
    assert!(host
        .end()
        .summary_json
        .unwrap()
        .contains("stopped by the person"));
}

#[test]
fn a_stop_request_without_a_run_is_refused_and_a_new_run_starts_unstopped() {
    let guard = RunGuard::new();
    assert!(!guard.request_stop());
    let first = guard.begin("a").expect("run");
    assert!(guard.request_stop());
    assert!(first.stop_requested());
    drop(first);
    let second = guard.begin("b").expect("run");
    assert!(
        !second.stop_requested(),
        "the request of a run ended with it"
    );
}

#[tokio::test]
async fn a_refused_admission_holds_no_guard_and_writes_nothing() {
    let mut host = FakeHost::new();
    host.eligibility = Eligibility::Refused(Refusal::NotATestVault);
    let guard = RunGuard::new();

    assert!(admit(&host, &guard, "run-1").await.is_err());

    assert!(guard.active().is_none());
    assert!(host.told().is_empty());
}
