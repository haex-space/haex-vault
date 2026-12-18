//! The proof of the run engine that nothing syncs (spec 111 T042, SC-009): the digest of what the
//! sync would send is taken before the first check and after the last, and a difference fails the
//! run.

use super::guard::RunGuard;
use super::runner::start;
use super::runner_tests::{check, outcomes, passes, plan, suite, FakeHost};

#[tokio::test]
async fn a_run_that_leaves_the_sync_digest_alone_adds_no_result() {
    let host = FakeHost::new();
    host.digests
        .lock()
        .unwrap()
        .extend([Some([1; 32]), Some([1; 32])]);
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    let result = start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    assert_eq!(outcomes(&host), [("platform.a".into(), "passed".into())]);
    assert_eq!(result.summary.failed, 0);
}

#[tokio::test]
async fn a_run_that_changed_what_syncs_fails_with_a_result_of_its_own() {
    let host = FakeHost::new();
    host.digests
        .lock()
        .unwrap()
        .extend([Some([1; 32]), Some([2; 32])]);
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    let result = start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    let rows = host.results();
    let proof = rows.last().expect("the proof is the last result");
    assert_eq!(
        (proof.suite.as_str(), proof.check_id.as_str(), proof.seq),
        ("sync-proof", "sync-proof.nothing-synced", 2)
    );
    assert_eq!(proof.outcome, "failed");
    assert_eq!((result.state, result.summary.failed), ("done", 1));
}

#[tokio::test]
async fn a_digest_that_cannot_be_read_after_the_run_fails_the_proof() {
    let host = FakeHost::new();
    host.digests.lock().unwrap().extend([Some([1; 32]), None]);
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    let result = start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    assert_eq!(host.results().last().expect("proof").outcome, "failed");
    assert_eq!(result.summary.failed, 1);
}

#[tokio::test]
async fn a_digest_that_cannot_be_read_before_the_run_refuses_the_start() {
    let host = FakeHost::new();
    host.digests.lock().unwrap().push_back(None);
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect_err("a run without a before digest proves nothing");

    assert!(host.told().is_empty(), "a refused start leaves no trace");
}
