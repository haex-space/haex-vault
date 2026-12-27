//! The faults of SC-002, seeded into the suite of an extension (spec 111 T053): one run records the
//! failing check and a cause that matches the fault, so nobody has to run it again (FR-015).

use super::*;

/// The check, what it tried and what it saw of the only failure of one run of `backend`.
async fn failure_of(backend: FakeExtension) -> (String, String, String) {
    let host = FakeHost::new();
    let backend = Arc::new(backend);
    let extensions = [extension_plan(backend.clone(), &["files"])];

    let result = start(&host, &RunGuard::new(), with(plan(&[]), &extensions))
        .await
        .expect("run");

    assert_eq!(result.summary.failed, 1);
    let calls = backend
        .asked()
        .iter()
        .filter(|asked| matches!(asked, Asked::Call { .. }))
        .count();
    assert_eq!(calls, 1, "the suite ran once");
    let failed = host
        .results()
        .into_iter()
        .find(|row| row.outcome == "failed")
        .expect("a failed check");
    assert_eq!(failed.source, "ext-1");
    (
        failed.check_id,
        failed.tried.unwrap_or_default(),
        failed.detail.unwrap_or_default(),
    )
}

#[tokio::test]
async fn a_policy_that_blocks_the_frame_is_named_with_its_reason() {
    let mut backend = FakeExtension::new(Vec::new());
    backend.call = Err(CallFailure {
        kind: FailureKind::NotStarted,
        message: "the policy of the window blocks the frame".to_owned(),
    });
    let (check, tried, seen) = failure_of(backend).await;
    assert_eq!(check, "files.frame");
    assert_eq!(tried, "start the frame of the extension");
    assert_eq!(seen, "the policy of the window blocks the frame");
}

#[tokio::test]
async fn a_file_that_cannot_be_opened_is_named_with_the_error_of_the_open() {
    let mut open = raw(1, "files", "failed");
    open.check_id = Some("files.open".to_owned());
    open.detail = Some("the stream did not open: 1002: permission denied".to_owned());
    let (check, _, seen) =
        failure_of(FakeExtension::new(vec![open, raw(2, "files", "skipped")])).await;
    assert_eq!(check, "files.open");
    assert_eq!(seen, "the stream did not open: 1002: permission denied");
}

#[tokio::test]
async fn a_stalled_step_is_named_with_the_last_result_before_it() {
    let mut backend = FakeExtension::new(vec![raw(1, "files", "passed")]);
    backend.call = Err(CallFailure {
        kind: FailureKind::TimedOut,
        message: "the extension did not answer in time".to_owned(),
    });
    let (check, tried, seen) = failure_of(backend).await;
    assert_eq!(check, "files.deadline");
    assert_eq!(tried, "run the suite inside its deadline");
    assert_eq!(
        seen,
        "did not finish within 30000 ms; it stopped after the result files.check-1"
    );
}
