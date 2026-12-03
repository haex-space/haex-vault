//! A link that broke is continued without a new code (spec 106, user story 3, FR-010 to FR-012,
//! SC-003, SC-007): the new device keeps what it stored, the main device sends what is missing.

use super::resume_support::{
    break_link, continue_link, record_of, several_groups, thread_sizes, write_threads, Cut,
};
use super::tests::{effective_devices, pending_of};
use super::*;
use crate::sync::change::PAGE_BUDGET;

const CUTS: [Cut; 3] = [
    Cut::BeforeTheFirstPage,
    Cut::BetweenPages,
    Cut::AfterTheLastPage,
];

/// Breaks a link of a vault of several pages at `cut` and returns everything the break left.
async fn broken(
    cut: Cut,
) -> (
    crate::sync::test_support::Member,
    super::tests::Newcomer,
    super::resume_support::Broken,
) {
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();
    let broken = break_link(&main, &joiner, &code, cut, 1_000).await;
    (main, joiner, broken)
}

#[tokio::test]
async fn a_cut_leaves_the_records_on_both_sides_and_no_link() {
    for cut in CUTS {
        let (main, joiner, broken) = broken(cut).await;

        assert!(
            broken.host.is_err(),
            "{cut:?}: the main device saw the break"
        );
        assert!(
            broken.join.is_err(),
            "{cut:?}: the new device saw the break"
        );
        let record = record_of(&joiner.device).unwrap_or_else(|| panic!("{cut:?}: no record"));
        assert_eq!(record.host_endpoint, main.keys.endpoint_id);
        let pending = pending_of(&main.device);
        assert_eq!(
            pending.len(),
            1,
            "{cut:?}: the main device keeps its record"
        );
        assert_eq!(pending[0].state, pending::State::Transferring);
        assert_eq!(
            pending[0].link_id, record.link_id,
            "both sides name the link the same way"
        );
        assert!(
            !effective_devices(&main.device, &main.vault)
                .contains(&(joiner.keys.device_pubkey, false)),
            "{cut:?}: nothing is published for a link that did not end"
        );
    }
}

#[tokio::test]
async fn the_continuation_ends_with_the_complete_vault_whatever_moment_it_broke_at() {
    for cut in CUTS {
        let (main, joiner, broken) = broken(cut).await;
        let record = record_of(&joiner.device).expect("record");

        let run = continue_link(&main, &joiner, &record, 2_000).await;

        run.host
            .as_ref()
            .unwrap_or_else(|e| panic!("{cut:?}: the main device: {e}"));
        run.join
            .as_ref()
            .unwrap_or_else(|e| panic!("{cut:?}: the new device: {e}"));
        assert_eq!(
            thread_sizes(&joiner.device),
            thread_sizes(&main.device),
            "{cut:?}: the vault is complete and equal to the main device's"
        );
        assert!(
            effective_devices(&main.device, &main.vault)
                .contains(&(joiner.keys.device_pubkey, false)),
            "{cut:?}: the new device is on the list as after an uninterrupted link"
        );
        assert!(pending_of(&main.device).is_empty(), "{cut:?}: record done");
        assert_eq!(
            record_of(&joiner.device),
            None,
            "{cut:?}: nothing to continue"
        );
        assert_eq!(
            pending_of(&joiner.device).len(),
            1,
            "{cut:?}: awaits the list"
        );
        let _ = broken;
    }
}

/// SC-003: the pages sent over both attempts are at most a tenth above the vault's size plus one
/// page.
#[tokio::test]
async fn the_total_sent_is_within_a_tenth_of_the_vault_and_one_page() {
    for cut in CUTS {
        let (main, joiner, broken) = broken(cut).await;
        let record = record_of(&joiner.device).expect("record");
        let total = record.total;

        let run = continue_link(&main, &joiner, &record, 2_000).await;
        run.join.as_ref().expect("continued");

        let sent = broken.sent + run.host_timings.bytes;
        let bound = total + total / 10 + PAGE_BUDGET as u64;
        assert!(
            sent <= bound,
            "{cut:?}: {sent} B sent for a vault of {total} B (at most {bound} B)"
        );
    }
}

/// FR-012: a break does not send the part again that the new device stored.
#[tokio::test]
async fn pages_the_new_device_stored_are_not_sent_again() {
    let (main, joiner, broken) = broken(Cut::BetweenPages).await;
    let record = record_of(&joiner.device).expect("record");
    assert!(record.done > 0, "some pages were stored before the cut");

    let run = continue_link(&main, &joiner, &record, 2_000).await;
    run.join.as_ref().expect("continued");

    assert!(
        run.host_timings.bytes < record.total,
        "{} B again of {} B, {} B were confirmed before",
        run.host_timings.bytes,
        record.total,
        broken.sent
    );
}

/// SC-007 after a continuation: the two devices agree within a page, and the main device is never
/// ahead.
#[tokio::test]
async fn after_a_continuation_the_devices_agree_within_a_page() {
    let (main, joiner, _) = broken(Cut::BetweenPages).await;
    let record = record_of(&joiner.device).expect("record");

    let run = continue_link(&main, &joiner, &record, 2_000).await;
    run.join.as_ref().expect("continued");

    let (mut host, mut join) = (record.done, record.done);
    for (moment, (is_host, progress)) in run.timeline.iter().enumerate() {
        if *is_host {
            host = progress.done;
        } else {
            join = progress.done;
        }
        assert!(
            host <= join,
            "moment {moment}: the main device shows {host} B, more than the new device's {join} B"
        );
        assert!(
            join - host <= PAGE_BUDGET as u64,
            "moment {moment}: the main device shows {host} B and the new device {join} B"
        );
    }
}

/// FR-019: after a continuation the percentage does not fall back and never passes the total.
#[tokio::test]
async fn progress_continues_where_it_stopped_and_stays_within_the_total() {
    let (main, joiner, _) = broken(Cut::BetweenPages).await;
    let record = record_of(&joiner.device).expect("record");

    let run = continue_link(&main, &joiner, &record, 2_000).await;
    run.join.as_ref().expect("continued");

    for side in [true, false] {
        let values: Vec<_> = run
            .timeline
            .iter()
            .filter(|(is_host, _)| *is_host == side)
            .map(|(_, progress)| *progress)
            .collect();
        let who = if side { "main" } else { "new" };
        let first = values.first().expect("a first value");
        assert!(
            first.done >= record.done.saturating_sub(PAGE_BUDGET as u64),
            "{who}: starts at {} B, the break left {} B",
            first.done,
            record.done
        );
        assert!(
            values.windows(2).all(|w| w[0].done <= w[1].done),
            "{who}: never goes back"
        );
        assert!(
            values.iter().all(|p| p.done <= p.total),
            "{who}: never passes the total"
        );
        let last = values.last().expect("a last value");
        assert_eq!(last.done, last.total, "{who}: ends at the total");
        assert!(
            values.windows(2).all(|w| w[0].total <= w[1].total),
            "{who}: the total never shrinks"
        );
    }
}

/// FR-019: data the main device gained while the link was paused raises the total without taking
/// progress back.
#[tokio::test]
async fn data_gained_while_paused_raises_the_total_and_not_below_what_was_done() {
    let (main, joiner, _) = broken(Cut::BetweenPages).await;
    let record = record_of(&joiner.device).expect("record");
    write_threads(&main.device, "late", 2, 1_500_000);

    let run = continue_link(&main, &joiner, &record, 2_000).await;
    run.join.as_ref().expect("continued");

    let first = run
        .timeline
        .iter()
        .find(|(is_host, _)| *is_host)
        .expect("first")
        .1;
    let last = run.timeline.last().expect("last").1;
    assert!(
        last.total > record.total,
        "the total grew: {} B",
        last.total
    );
    assert!(first.done >= record.done.saturating_sub(PAGE_BUDGET as u64));
    assert_eq!(thread_sizes(&joiner.device), thread_sizes(&main.device));
}

/// T059: the new device keeps a record from the plan on, and an uninterrupted link leaves none.
#[tokio::test]
async fn an_uninterrupted_link_leaves_no_record_to_continue() {
    use super::tests::link;
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();

    let run = link(
        &main,
        &joiner,
        &code,
        &code,
        Decision::Accept { as_main: false },
        crate::sync::handshake::local_schema(),
    )
    .await;

    run.join.expect("linked");
    assert_eq!(record_of(&joiner.device), None);
    assert!(pending_of(&main.device).is_empty());
}
