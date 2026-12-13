//! Tests of the check types and the registry of suites (spec 111 T008).

use std::time::Duration;

use super::suite::{validate, Check, CheckFuture, Outcome, Progress, Suite};

fn passes(_: Progress) -> CheckFuture {
    Box::pin(async { Outcome::Passed })
}

fn check(id: &'static str, depends_on: &'static [&'static str]) -> Check {
    Check {
        id,
        name: id,
        depends_on,
        deadline: Duration::from_secs(5),
        run: Box::new(passes),
    }
}

fn suite(id: &'static str, checks: Vec<Check>) -> Suite {
    Suite { id, checks }
}

#[test]
fn ids_are_unique_across_suites() {
    let suites = [
        suite("platform", vec![check("platform.a", &[])]),
        suite("files", vec![check("platform.a", &[])]),
    ];
    let error = validate(&suites).expect_err("a repeated id is refused");
    assert!(error.contains("platform.a"), "{error}");
}

#[test]
fn a_dependency_must_name_an_earlier_check() {
    let unknown = [suite("platform", vec![check("platform.a", &["nope"])])];
    assert!(validate(&unknown).expect_err("unknown").contains("nope"));

    let later = [suite(
        "platform",
        vec![
            check("platform.a", &["platform.b"]),
            check("platform.b", &[]),
        ],
    )];
    assert!(validate(&later)
        .expect_err("a dependency on a later check")
        .contains("platform.b"));

    let fine = [suite(
        "platform",
        vec![
            check("platform.a", &[]),
            check("platform.b", &["platform.a"]),
        ],
    )];
    validate(&fine).expect("an earlier dependency is fine");
}

#[test]
fn an_outcome_names_itself_for_the_store() {
    let cases = [
        (Outcome::Passed, "passed"),
        (
            Outcome::Failed {
                tried: "x".into(),
                seen: "y".into(),
            },
            "failed",
        ),
        (Outcome::Skipped { reason: "r".into() }, "skipped"),
        (
            Outcome::NotApplicable { reason: "r".into() },
            "not_applicable",
        ),
        (
            Outcome::Measurement {
                value: 1.0,
                unit: "ms".into(),
                target: Some(2.0),
            },
            "measurement",
        ),
    ];
    for (outcome, name) in cases {
        assert_eq!(outcome.name(), name);
    }
}

#[tokio::test]
async fn a_check_runs_and_gives_its_outcome() {
    let check = check("platform.a", &[]);
    assert_eq!((check.run)(Progress::default()).await, Outcome::Passed);
}

#[test]
fn progress_remembers_the_last_step() {
    let progress = Progress::default();
    assert_eq!(progress.last(), None);
    progress.step("opening the file");
    progress.step("reading at 4096");
    assert_eq!(progress.last().as_deref(), Some("reading at 4096"));
    let shared = progress.clone();
    shared.step("closing");
    assert_eq!(progress.last().as_deref(), Some("closing"));
}
