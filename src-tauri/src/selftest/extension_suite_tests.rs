//! Harvesting the results of an extension that delivers suites (spec 111 T045,
//! contracts/test-extension.md): valid rows are kept and labelled, invalid ones are dropped and
//! counted with the reason, the limits hold across a run, and a frame that does not start or a call
//! over its deadline is a failed check.

use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;

use super::extension_suite::{
    harvest, run_suite, CallFailure, ExtensionBackend, ExtensionRef, FailureKind, HarvestBudget,
    RawRow, RawRows, MAX_BYTES, MAX_ROWS,
};

#[path = "extension_suite_budget_tests.rs"]
mod budget_tests;
#[path = "extension_suite_timeout_tests.rs"]
mod timeout_tests;

fn extension() -> ExtensionRef {
    ExtensionRef {
        id: "ext-1".to_owned(),
        name: "Self-test".to_owned(),
    }
}

fn suites() -> Vec<String> {
    vec!["files".to_owned()]
}

fn raw(seq: i64) -> RawRow {
    RawRow {
        seq: Some(seq),
        suite: Some("files".to_owned()),
        check_id: Some(format!("files.check-{seq}")),
        name: Some(format!("Check {seq}")),
        outcome: Some("passed".to_owned()),
        duration_ms: Some(12),
        detail: None,
        value: None,
        unit: None,
        target: None,
    }
}

fn harvested(rows: Vec<RawRow>) -> super::extension_suite::Harvest {
    harvest(
        &extension(),
        &suites(),
        RawRows { rows, omitted: 0 },
        1,
        &mut HarvestBudget::default(),
    )
}

fn reasons(h: &super::extension_suite::Harvest) -> Vec<(String, u64)> {
    h.dropped
        .iter()
        .map(|d| (d.reason.clone(), d.count))
        .collect()
}

#[test]
fn valid_rows_are_kept_in_order_and_labelled_with_the_extension() {
    let mut second = raw(2);
    second.outcome = Some("failed".to_owned());
    second.detail = Some("the stream ended early".to_owned());
    let h = harvested(vec![second, raw(1)]);

    assert!(h.dropped.is_empty());
    assert_eq!(h.rows.len(), 2);
    assert_eq!(h.rows[0].check_id, "files.check-1");
    assert_eq!(h.rows[1].check_id, "files.check-2");
    assert_eq!(h.rows[1].outcome, "failed");
    assert_eq!(h.rows[1].detail.as_deref(), Some("the stream ended early"));
    assert!(h.rows.iter().all(|r| r.source == "ext-1"));
    assert!(h.rows.iter().all(|r| !r.judged));
}

#[test]
fn the_rows_continue_the_numbering_of_the_run() {
    let h = harvest(
        &extension(),
        &suites(),
        RawRows {
            rows: vec![raw(1), raw(2)],
            omitted: 0,
        },
        7,
        &mut HarvestBudget::default(),
    );
    assert_eq!(h.rows.iter().map(|r| r.seq).collect::<Vec<_>>(), [7, 8]);
}

#[test]
fn a_measurement_keeps_its_number_unit_and_target() {
    let mut row = raw(1);
    row.outcome = Some("measurement".to_owned());
    row.value = Some(41.5);
    row.unit = Some("ms".to_owned());
    row.target = Some(50.0);
    let h = harvested(vec![row]);
    assert_eq!(h.rows[0].value, Some(41.5));
    assert_eq!(h.rows[0].unit.as_deref(), Some("ms"));
    assert_eq!(h.rows[0].target, Some(50.0));
}

#[test]
fn a_measurement_unit_uses_only_the_aggregate_text_budget() {
    let mut row = raw(1);
    row.outcome = Some("measurement".to_owned());
    row.value = Some(41.5);
    row.unit = Some("界".repeat(100));

    let h = harvested(vec![row]);

    assert_eq!(h.rows.len(), 1);
    assert_eq!(h.rows[0].unit.as_deref(), Some("界".repeat(100).as_str()));
}

#[test]
fn a_number_on_a_row_that_is_no_measurement_is_not_kept() {
    let mut row = raw(1);
    row.value = Some(3.0);
    row.unit = Some("ms".to_owned());
    let h = harvested(vec![row]);
    assert_eq!(h.rows[0].value, None);
    assert_eq!(h.rows[0].unit, None);
}

#[test]
fn a_row_with_an_unknown_outcome_is_dropped_and_counted() {
    let mut row = raw(1);
    row.outcome = Some("great".to_owned());
    let h = harvested(vec![row, raw(2)]);
    assert_eq!(h.rows.len(), 1);
    assert_eq!(reasons(&h), [("unknown outcome".to_owned(), 1)]);
    assert_eq!(h.dropped[0].source, "ext-1");
}

#[test]
fn a_row_of_a_suite_the_extension_did_not_list_is_dropped() {
    let mut row = raw(1);
    row.suite = Some("other".to_owned());
    let h = harvested(vec![row]);
    assert!(h.rows.is_empty());
    assert_eq!(reasons(&h), [("unknown suite".to_owned(), 1)]);
}

#[test]
fn rows_with_over_long_text_are_dropped() {
    let mut id = raw(1);
    id.check_id = Some("x".repeat(129));
    let mut name = raw(2);
    name.name = Some("x".repeat(257));
    let mut detail = raw(3);
    detail.detail = Some("x".repeat(8 * 1024 + 1));
    let h = harvested(vec![id, name, detail, raw(4)]);
    assert_eq!(h.rows.len(), 1);
    assert_eq!(reasons(&h), [("text too long".to_owned(), 3)]);
}

#[test]
fn name_and_check_id_limits_count_characters() {
    let mut row = raw(1);
    row.name = Some("界".repeat(256));
    row.check_id = Some("界".repeat(128));
    let h = harvested(vec![row]);
    assert_eq!(h.rows.len(), 1);
    assert!(h.dropped.is_empty());
}

#[test]
fn text_at_the_limit_is_kept() {
    let mut row = raw(1);
    row.check_id = Some("x".repeat(128));
    row.name = Some("x".repeat(256));
    row.detail = Some("x".repeat(8 * 1024));
    assert_eq!(harvested(vec![row]).rows.len(), 1);
}

#[test]
fn rows_with_a_missing_field_or_a_duration_out_of_range_are_dropped() {
    let mut no_check = raw(1);
    no_check.check_id = None;
    let mut no_seq = raw(2);
    no_seq.seq = None;
    let mut negative = raw(3);
    negative.duration_ms = Some(-1);
    let mut long = raw(4);
    long.duration_ms = Some(3_600_001);
    let h = harvested(vec![no_check, no_seq, negative, long]);
    assert!(h.rows.is_empty());
    assert_eq!(
        reasons(&h),
        [
            ("duration out of range".to_owned(), 2),
            ("missing field".to_owned(), 2)
        ]
    );
}

#[test]
fn rows_with_numbers_that_are_not_finite_are_dropped() {
    let mut nan = raw(1);
    nan.outcome = Some("measurement".to_owned());
    nan.value = Some(f64::NAN);
    nan.unit = Some("ms".to_owned());
    let mut infinite = raw(2);
    infinite.outcome = Some("measurement".to_owned());
    infinite.value = Some(1.0);
    infinite.unit = Some("ms".to_owned());
    infinite.target = Some(f64::INFINITY);
    let h = harvested(vec![nan, infinite]);
    assert!(h.rows.is_empty());
    assert_eq!(reasons(&h), [("number not finite".to_owned(), 2)]);
}

#[test]
fn a_measurement_without_a_value_or_unit_is_dropped() {
    let mut row = raw(1);
    row.outcome = Some("measurement".to_owned());
    let h = harvested(vec![row]);
    assert!(h.rows.is_empty());
    assert_eq!(reasons(&h), [("missing field".to_owned(), 1)]);
}

#[test]
fn a_second_row_with_the_same_seq_is_dropped() {
    let h = harvested(vec![raw(1), raw(1)]);
    assert_eq!(h.rows.len(), 1);
    assert_eq!(reasons(&h), [("duplicate seq".to_owned(), 1)]);
}

#[test]
fn at_most_500_rows_are_kept_and_the_rest_counted() {
    let rows = (1..=i64::try_from(MAX_ROWS).unwrap() + 3)
        .map(raw)
        .collect();
    let h = harvested(rows);
    assert_eq!(h.rows.len(), MAX_ROWS);
    assert_eq!(reasons(&h), [("more than 500 rows".to_owned(), 3)]);
}

#[test]
fn rows_the_read_left_out_count_as_over_the_row_limit() {
    let rows = (1..=i64::try_from(MAX_ROWS).unwrap()).map(raw).collect();
    let h = harvest(
        &extension(),
        &suites(),
        RawRows { rows, omitted: 40 },
        1,
        &mut HarvestBudget::default(),
    );
    assert_eq!(h.rows.len(), MAX_ROWS);
    assert_eq!(
        reasons(&h),
        [("not read: past the read window".to_owned(), 40)]
    );
}

#[test]
fn rows_past_256_kib_of_text_are_dropped() {
    let rows: Vec<RawRow> = (1..=40)
        .map(|seq| {
            let mut row = raw(seq);
            row.detail = Some("x".repeat(8 * 1024));
            row
        })
        .collect();
    let h = harvested(rows);
    let kept = h.rows.len();
    assert!((30..40).contains(&kept), "kept {kept}");
    let bytes: usize = h
        .rows
        .iter()
        .map(|r| r.detail.as_ref().map_or(0, String::len))
        .sum();
    assert!(bytes <= MAX_BYTES);
    assert_eq!(
        reasons(&h),
        [("more than 256 KiB".to_owned(), 40 - kept as u64)]
    );
}

#[test]
fn text_is_kept_as_it_came_and_never_turned_into_markup() {
    let mut row = raw(1);
    row.detail = Some("<script>alert(1)</script> & <b>bold</b>".to_owned());
    let h = harvested(vec![row]);
    assert_eq!(
        h.rows[0].detail.as_deref(),
        Some("<script>alert(1)</script> & <b>bold</b>")
    );
}

/// What the app can call and read, with the answers a test sets.
#[derive(Default)]
struct FakeBackend {
    rows: Vec<RawRow>,
    omitted: u64,
    call: Option<CallFailure>,
    read_error: Option<String>,
    delete_error: Option<String>,
    log: Mutex<Vec<String>>,
}

impl FakeBackend {
    fn told(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

#[async_trait]
impl ExtensionBackend for FakeBackend {
    async fn call(&self, run_id: &str, suite: &str, deadline: Duration) -> Result<(), CallFailure> {
        self.log
            .lock()
            .unwrap()
            .push(format!("call {run_id} {suite} {}", deadline.as_millis()));
        self.call.clone().map_or(Ok(()), Err)
    }

    async fn read_rows(&self, run_id: &str, limit: usize) -> Result<RawRows, String> {
        self.log
            .lock()
            .unwrap()
            .push(format!("read {run_id} {limit}"));
        match &self.read_error {
            Some(error) => Err(error.clone()),
            None => Ok(RawRows {
                rows: self.rows.clone(),
                omitted: self.omitted,
            }),
        }
    }

    async fn delete_rows(&self, run_id: &str) -> Result<(), String> {
        self.log.lock().unwrap().push(format!("delete {run_id}"));
        match &self.delete_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
}

async fn run(backend: &FakeBackend) -> super::extension_suite::Delivered {
    run_suite(
        backend,
        &extension(),
        &suites(),
        "files",
        "run-1",
        Duration::from_millis(5000),
        1,
        &mut HarvestBudget::default(),
    )
    .await
}

#[tokio::test]
async fn a_suite_is_called_and_read_without_deleting_before_results_are_retained() {
    let backend = FakeBackend {
        rows: vec![raw(1), raw(2)],
        ..FakeBackend::default()
    };
    let delivered = run(&backend).await;

    assert_eq!(delivered.rows.len(), 2);
    assert!(delivered.dropped.is_empty());
    assert_eq!(backend.told(), ["call run-1 files 5000", "read run-1 1000"]);
}

#[tokio::test]
async fn invalid_rows_are_returned_without_deleting_before_results_are_retained() {
    let mut bad = raw(1);
    bad.outcome = Some("great".to_owned());
    let backend = FakeBackend {
        rows: vec![bad],
        ..FakeBackend::default()
    };
    let delivered = run(&backend).await;

    assert!(delivered.rows.is_empty());
    assert_eq!(delivered.dropped.len(), 1);
    assert!(!backend
        .told()
        .iter()
        .any(|entry| entry.starts_with("delete ")));
}

#[tokio::test]
async fn a_frame_that_does_not_start_is_a_failed_check_with_the_reason() {
    let backend = FakeBackend {
        call: Some(CallFailure {
            kind: FailureKind::NotStarted,
            message: "the policy of the window blocks the frame".to_owned(),
        }),
        ..FakeBackend::default()
    };
    let delivered = run(&backend).await;

    assert_eq!(delivered.rows.len(), 1);
    let row = &delivered.rows[0];
    assert_eq!(row.outcome, "failed");
    assert_eq!(row.suite, "files");
    assert_eq!(row.source, "ext-1");
    assert_eq!(row.seq, 1);
    assert!(row
        .detail
        .as_deref()
        .unwrap()
        .contains("policy of the window"));
    assert!(row.tried.is_some());
    // Nothing was written; the run coordinator still owns cleanup after it stores the delivery.
    assert!(!backend
        .told()
        .iter()
        .any(|entry| entry.starts_with("delete ")));
}

#[tokio::test]
async fn a_call_over_its_deadline_says_where_it_stopped() {
    let backend = FakeBackend {
        rows: vec![raw(1), raw(2)],
        call: Some(CallFailure {
            kind: FailureKind::TimedOut,
            message: "the extension did not answer in time".to_owned(),
        }),
        ..FakeBackend::default()
    };
    let delivered = run(&backend).await;

    // The two results it wrote before the deadline stay; a failed check follows them.
    assert_eq!(delivered.rows.len(), 3);
    assert_eq!(delivered.rows[0].outcome, "passed");
    let stopped = &delivered.rows[2];
    assert_eq!(stopped.outcome, "failed");
    assert_eq!(stopped.seq, 3);
    let seen = stopped.detail.as_deref().unwrap();
    assert!(seen.contains("5000 ms"), "{seen}");
    assert!(seen.contains("files.check-2"), "{seen}");
}

#[tokio::test]
async fn a_call_over_its_deadline_before_its_first_result_says_so() {
    let backend = FakeBackend {
        call: Some(CallFailure {
            kind: FailureKind::TimedOut,
            message: "the extension did not answer in time".to_owned(),
        }),
        ..FakeBackend::default()
    };
    let delivered = run(&backend).await;
    assert_eq!(delivered.rows.len(), 1);
    assert!(delivered.rows[0]
        .detail
        .as_deref()
        .unwrap()
        .contains("before its first result"));
}

#[tokio::test]
async fn a_failed_call_keeps_the_rows_written_before_it_and_adds_the_reason() {
    let backend = FakeBackend {
        rows: vec![raw(1)],
        call: Some(CallFailure {
            kind: FailureKind::Failed,
            message: "the connection to the extension ended".to_owned(),
        }),
        ..FakeBackend::default()
    };
    let delivered = run(&backend).await;
    assert_eq!(delivered.rows.len(), 2);
    assert_eq!(delivered.rows[1].outcome, "failed");
    assert!(delivered.rows[1]
        .detail
        .as_deref()
        .unwrap()
        .contains("connection to the extension ended"));
}

#[tokio::test]
async fn a_buffer_that_cannot_be_read_is_a_failed_check() {
    let backend = FakeBackend {
        read_error: Some("no such table: selftest_results_no_sync".to_owned()),
        ..FakeBackend::default()
    };
    let delivered = run(&backend).await;
    assert_eq!(delivered.rows.len(), 1);
    assert_eq!(delivered.rows[0].outcome, "failed");
    assert!(delivered.rows[0]
        .detail
        .as_deref()
        .unwrap()
        .contains("no such table"));
}
