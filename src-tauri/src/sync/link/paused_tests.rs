//! The links a main device has paused (spec 106, FR-014 to FR-016): read from the database, listed
//! with the name and the end of the retention time, and cancelled one by one.

use super::resume_support::{break_link, continue_link, record_of, several_groups, Cut};
use super::tests::{newcomer, pending_of};
use super::*;
use crate::sync::keys;
use crate::sync::link::paused::{cancel, list, PausedLink};
use crate::sync::link::pending::MAX_AGE_MS;
use crate::sync::link::resume_host::ResumeHost;
use crate::sync::test_support::Member;
use tokio_util::sync::CancellationToken;

fn host_of(main: &Member) -> ResumeHost {
    super::resume_support::resume_host(main)
}

fn listed(main: &Member, now_ms: u64, live: Option<&str>) -> Vec<PausedLink> {
    list(
        &main.device.replica,
        main.vault,
        now_ms,
        live,
        &host_of(main),
    )
    .expect("list")
}

#[tokio::test]
async fn a_link_the_new_device_broke_off_is_listed_with_its_name_and_the_end_of_the_retention() {
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();
    break_link(&main, &joiner, &code, Cut::BetweenPages, 5_000).await;

    let paused = listed(&main, 6_000, None);

    assert_eq!(paused.len(), 1);
    assert_eq!(paused[0].new_device_name.as_deref(), Some("new laptop"));
    assert_eq!(paused[0].expires_at, 5_000 + MAX_AGE_MS as u64);
    let progress = paused[0]
        .progress
        .expect("the main device knows how far it got");
    assert!(
        progress.done > 0 && progress.done < progress.total,
        "{progress:?}"
    );
    assert_eq!(
        paused[0].link_id,
        keys::hex(&pending_of(&main.device)[0].link_id)
    );
}

#[tokio::test]
async fn a_link_older_than_the_retention_is_not_listed() {
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();
    break_link(&main, &joiner, &code, Cut::BetweenPages, 5_000).await;

    assert!(listed(&main, 5_000 + MAX_AGE_MS as u64 + 1, None).is_empty());
}

#[tokio::test]
async fn the_link_on_screen_is_not_a_paused_one() {
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();
    break_link(&main, &joiner, &code, Cut::BetweenPages, 5_000).await;
    let live = keys::hex(&joiner.keys.endpoint_id);

    assert!(listed(&main, 6_000, Some(&live)).is_empty());
    assert_eq!(listed(&main, 6_000, Some(&"00".repeat(32))).len(), 1);
}

#[tokio::test]
async fn a_link_that_a_continuation_runs_for_is_not_a_paused_one() {
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();
    break_link(&main, &joiner, &code, Cut::BetweenPages, 5_000).await;
    let host = host_of(&main);
    host.running
        .lock()
        .expect("lock")
        .insert(pending_of(&main.device)[0].link_id);

    let paused = list(&main.device.replica, main.vault, 6_000, None, &host).expect("list");

    assert!(paused.is_empty());
}

#[tokio::test]
async fn two_paused_links_are_both_listed_and_each_cancels_on_its_own() {
    let (main, first) = several_groups();
    let second = newcomer();
    let code = LinkCode::generate();
    break_link(&main, &first, &code, Cut::BetweenPages, 5_000).await;
    let other_code = LinkCode::generate();
    break_link(&main, &second, &other_code, Cut::BetweenPages, 5_100).await;
    assert_eq!(listed(&main, 6_000, None).len(), 2);
    let first_id = record_of(&first.device).expect("record").link_id;

    let known = cancel(&main.device.replica, &first_id).expect("cancel");

    assert!(known);
    let left = listed(&main, 6_000, None);
    assert_eq!(left.len(), 1, "the other one stays");
    assert_ne!(left[0].link_id, keys::hex(&first_id));
}

#[tokio::test]
async fn cancelling_a_link_that_is_not_there_says_so() {
    let (main, _joiner) = several_groups();

    assert!(!cancel(&main.device.replica, &[9; 32]).expect("cancel"));
}

#[tokio::test]
async fn a_new_device_that_returns_after_the_cancel_is_refused() {
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();
    break_link(&main, &joiner, &code, Cut::BetweenPages, 5_000).await;
    let record = record_of(&joiner.device).expect("record");
    cancel(&main.device.replica, &record.link_id).expect("cancel");

    let run = continue_link(&main, &joiner, &record, 6_000).await;

    assert!(
        matches!(run.host, Err(LinkError::Refused)),
        "{:?}",
        run.host
    );
    assert!(run.join.is_err());
}

#[tokio::test]
async fn the_paused_links_survive_a_restart_of_the_main_device() {
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();
    break_link(&main, &joiner, &code, Cut::BetweenPages, 5_000).await;
    let before = listed(&main, 6_000, None);

    // A restart builds a new host over the same database: nothing is kept in memory.
    let after = listed(&main, 6_000, None);

    assert_eq!(before, after);
    assert_eq!(after.len(), 1);
}

#[tokio::test]
async fn a_stop_before_the_plan_leaves_no_record_behind() {
    let main = Member::genesis();
    let joiner = newcomer();
    let code = LinkCode::generate();
    let cancel = CancellationToken::new();
    cancel.cancel();

    let (host, _) =
        super::vanishing_joiner::joiner_that_vanishes_with(&main, &joiner, &code, &cancel).await;

    assert!(
        matches!(host, Err(LinkError::Aborted(AbortReason::Cancelled))),
        "the stop is the result"
    );
    assert!(
        pending_of(&main.device).is_empty(),
        "the joiner never got a link id, so nothing can resume this record"
    );
}
