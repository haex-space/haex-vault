//! Tests for the time limit of one browser tool (spec 065 FR-030), on a paused clock.

use std::time::Duration;

use tokio::time::Instant;

use super::budget::{worked_for, UserWaits, TOOL_LIMIT};

#[tokio::test(start_paused = true)]
async fn a_call_that_never_ends_runs_out_of_its_time() {
    let before = Instant::now();
    worked_for(UserWaits::default(), TOOL_LIMIT).await;
    assert_eq!(before.elapsed(), Duration::from_secs(30));
}

#[tokio::test(start_paused = true)]
async fn waiting_for_the_user_does_not_count() {
    let waits = UserWaits::default();
    let question = waits.begin();
    let budget = tokio::spawn(worked_for(waits.clone(), TOOL_LIMIT));
    tokio::time::sleep(Duration::from_secs(300)).await;
    assert!(!budget.is_finished(), "the question is still open");
    drop(question);
    let before = Instant::now();
    budget.await.expect("the budget ends");
    assert!(before.elapsed() >= Duration::from_secs(29));
    assert!(!waits.any());
}
