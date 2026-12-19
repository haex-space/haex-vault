//! Tests of the judging of measurements (spec 111 T022, FR-016, SC-008): a value counts against its
//! target only on a reference device.

use super::guard::RunGuard;
use super::runner::{start, RunPlan};
use super::runner_tests::{check, suite, FakeHost};
use super::store::ResultRow;
use super::suite::{CheckFuture, Outcome, Progress};

fn slow(_: Progress) -> CheckFuture {
    Box::pin(async {
        Outcome::Measurement {
            value: 9500.0,
            unit: "ms".into(),
            target: Some(2000.0),
        }
    })
}

fn quick(_: Progress) -> CheckFuture {
    Box::pin(async {
        Outcome::Measurement {
            value: 800.0,
            unit: "ms".into(),
            target: Some(2000.0),
        }
    })
}

fn without_target(_: Progress) -> CheckFuture {
    Box::pin(async {
        Outcome::Measurement {
            value: 42.0,
            unit: "MiB".into(),
            target: None,
        }
    })
}

async fn measure(run: fn(Progress) -> CheckFuture, reference_device: bool) -> ResultRow {
    let host = FakeHost::new();
    let suites = [suite("memory", vec![check("memory.m", &[], run)])];
    start(
        &host,
        &RunGuard::new(),
        RunPlan {
            run_id: "run-1".to_owned(),
            vault_kind: "custom".to_owned(),
            suites: &suites,
            reference_device,
            extensions: &[],
        },
    )
    .await
    .expect("run");
    host.results().remove(0)
}

#[tokio::test]
async fn the_same_slow_value_fails_on_a_reference_device() {
    let row = measure(slow, true).await;
    assert_eq!(row.outcome, "failed");
    assert!(row.judged);
    assert_eq!(
        (row.value, row.unit.as_deref(), row.target),
        (Some(9500.0), Some("ms"), Some(2000.0))
    );
    let seen = row.detail.as_deref().unwrap();
    assert!(seen.contains("9500") && seen.contains("2000"), "{seen}");
}

#[tokio::test]
async fn the_same_slow_value_only_informs_on_any_other_device() {
    let row = measure(slow, false).await;
    assert_eq!(row.outcome, "measurement");
    assert!(!row.judged);
    assert_eq!(
        (row.value, row.unit.as_deref(), row.target),
        (Some(9500.0), Some("ms"), Some(2000.0))
    );
}

#[tokio::test]
async fn a_value_within_its_target_passes_on_a_reference_device() {
    let row = measure(quick, true).await;
    assert_eq!(row.outcome, "passed");
    assert!(row.judged);
    assert_eq!(row.value, Some(800.0));
    assert_eq!(row.target, Some(2000.0));
}

#[tokio::test]
async fn a_measurement_without_a_target_is_never_judged() {
    for reference_device in [true, false] {
        let row = measure(without_target, reference_device).await;
        assert_eq!(row.outcome, "measurement");
        assert!(!row.judged);
        assert_eq!(row.target, None);
    }
}
