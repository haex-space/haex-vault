use super::*;
use crate::sync::link::status::LinkingStage;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// The status events a host emitted, in order.
type Events = Arc<Mutex<Vec<Option<LinkingStatus>>>>;

/// A host whose status events land in the returned list.
fn host() -> (Arc<Shared>, Events) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let shared = Arc::new(Shared {
        slot: Mutex::new(Slot::Idle),
        next_id: Mutex::new(0),
        emit: Arc::new(move |status| sink.lock().expect("lock").push(status)),
    });
    (shared, events)
}

/// A device awaiting the user's answer under code `id`, with the decision already taken when
/// `decided` (the answer was yes).
fn awaiting(shared: &Shared, id: u64, decided: bool) {
    let (decide, _answer) = oneshot::channel();
    *shared.slot() = Slot::Awaiting {
        id,
        name: "laptop".into(),
        decide: (!decided).then_some(decide),
        progress: None,
        remote_id: "ab".repeat(32),
        link_id: None,
        cancel: CancellationToken::new(),
        question: None,
    };
}

fn progress(done: u64, total: u64) -> LinkProgress {
    LinkProgress { done, total }
}

fn stage_of(shared: &Shared) -> Option<LinkingStage> {
    shared.slot().status().map(|status| status.stage)
}

#[test]
fn before_the_transfer_a_waiting_device_is_awaiting_the_answer_without_progress() {
    let (shared, _) = host();
    awaiting(&shared, 1, false);

    let status = shared.slot().status().expect("a status");

    assert_eq!(status.stage, LinkingStage::AwaitingConfirmation);
    assert_eq!(status.progress, None);
    assert_eq!(status.new_device_name.as_deref(), Some("laptop"));
}

#[test]
fn the_first_progress_turns_the_stage_to_transferring_and_is_announced() {
    let (shared, events) = host();
    awaiting(&shared, 1, true);

    shared.transferred(1, progress(0, 1_000));

    assert_eq!(stage_of(&shared), Some(LinkingStage::Transferring));
    let events = events.lock().expect("lock");
    assert_eq!(events.len(), 1);
    let status = events[0].as_ref().expect("a status");
    assert_eq!(status.stage, LinkingStage::Transferring);
    assert_eq!(status.progress, Some(progress(0, 1_000)));
}

#[test]
fn progress_within_the_same_percent_is_not_announced_again() {
    let (shared, events) = host();
    awaiting(&shared, 1, true);

    shared.transferred(1, progress(0, 1_000));
    shared.transferred(1, progress(5, 1_000));
    shared.transferred(1, progress(9, 1_000));
    shared.transferred(1, progress(10, 1_000));
    shared.transferred(1, progress(1_000, 1_000));

    let percents: Vec<u8> = events
        .lock()
        .expect("lock")
        .iter()
        .map(|status| {
            status
                .as_ref()
                .and_then(|s| s.progress)
                .expect("progress")
                .percent()
        })
        .collect();
    assert_eq!(percents, [0, 1, 100], "one event per new whole percent");
}

#[test]
fn a_changed_total_is_announced_even_at_the_same_percent() {
    let (shared, events) = host();
    awaiting(&shared, 1, true);

    shared.transferred(1, progress(0, 1_000));
    shared.transferred(1, progress(0, 2_000));

    assert_eq!(events.lock().expect("lock").len(), 2);
}

#[test]
fn progress_of_a_code_that_is_gone_is_ignored() {
    let (shared, events) = host();
    awaiting(&shared, 2, true);

    shared.transferred(1, progress(500, 1_000));

    assert_eq!(stage_of(&shared), Some(LinkingStage::AwaitingConfirmation));
    assert!(events.lock().expect("lock").is_empty());
}

#[test]
fn progress_without_a_waiting_device_is_ignored() {
    let (shared, events) = host();

    shared.transferred(1, progress(500, 1_000));
    *shared.slot() = Slot::CodeShown {
        id: 1,
        cancel: CancellationToken::new(),
    };
    shared.transferred(1, progress(500, 1_000));

    assert_eq!(stage_of(&shared), Some(LinkingStage::CodeShown));
    assert!(events.lock().expect("lock").is_empty());
}

#[test]
fn the_end_of_the_link_clears_the_status_after_a_transfer() {
    let (shared, events) = host();
    awaiting(&shared, 1, true);
    shared.transferred(1, progress(1_000, 1_000));

    shared.finish(1);

    assert_eq!(stage_of(&shared), None);
    assert_eq!(events.lock().expect("lock").last(), Some(&None));
}

/// How many events a run of `done` values produced, announced against `total`.
fn announced(total: u64, steps: &[u64]) -> usize {
    let (shared, events) = host();
    awaiting(&shared, 1, true);
    for done in steps {
        shared.transferred(1, progress(*done, total));
    }
    let count = events.lock().expect("lock").len();
    count
}

#[test]
fn a_large_vault_is_announced_again_after_a_megabyte_inside_one_percent() {
    // 1 GB: one percent is 10 MB, so the speed on the screen would be fed ten times too rarely.
    let events = announced(
        1_000_000_000,
        &[0, 500_000, 999_999, 1_000_000, 1_500_000, 2_000_000],
    );

    assert_eq!(
        events, 3,
        "the first value, then one more megabyte, then another"
    );
}

#[test]
fn less_than_a_megabyte_inside_one_percent_is_not_announced() {
    let events = announced(1_000_000_000, &[0, 100_000, 400_000, 999_999]);

    assert_eq!(events, 1, "only the first value");
}

#[test]
fn a_vault_below_a_megabyte_is_announced_per_percent_only() {
    // 500 kB: a megabyte is more than the whole transfer, so the percent alone decides.
    let events = announced(500_000, &[0, 1_000, 4_999, 5_000, 499_999, 500_000]);

    assert_eq!(events, 4, "0 %, 1 %, 99 % and 100 %");
}

#[test]
fn the_status_of_a_waiting_device_names_its_endpoint_for_the_connection_info() {
    let (shared, _events) = host();
    awaiting(&shared, 1, false);

    let status = shared.slot().status().expect("a status");

    assert_eq!(status.remote_id, Some("ab".repeat(32)));
}

fn link_host() -> (LinkHost, Events) {
    let events: Events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    (
        LinkHost::new(Arc::new(move |status| {
            sink.lock().expect("lock").push(status)
        })),
        events,
    )
}

#[test]
fn a_continued_link_shows_as_a_transfer_with_the_progress_of_all_attempts() {
    let (host, events) = link_host();

    host.resume_progress(Some("laptop".into()), progress(400, 1_000));

    let status = host.status().expect("a status");
    assert_eq!(status.stage, LinkingStage::Transferring);
    assert_eq!(status.new_device_name.as_deref(), Some("laptop"));
    assert_eq!(status.progress, Some(progress(400, 1_000)));
    assert_eq!(events.lock().expect("lock").len(), 1, "announced");
}

#[test]
fn the_end_of_a_continuation_takes_what_it_showed_away() {
    let (host, events) = link_host();
    host.resume_progress(None, progress(1, 2));

    host.resume_ended();

    assert_eq!(host.status(), None);
    assert_eq!(events.lock().expect("lock").last(), Some(&None));
}

#[test]
fn a_continuation_does_not_push_aside_a_new_device_that_waits_for_its_answer() {
    let (host, _) = link_host();
    *host.shared.slot() = Slot::Awaiting {
        id: 1,
        name: "waiting".into(),
        decide: None,
        progress: None,
        remote_id: "ab".repeat(32),
        link_id: None,
        cancel: CancellationToken::new(),
        question: None,
    };

    host.resume_progress(Some("other".into()), progress(1, 2));
    host.resume_ended();

    let status = host.status().expect("still on screen");
    assert_eq!(status.stage, LinkingStage::AwaitingConfirmation);
    assert_eq!(status.new_device_name.as_deref(), Some("waiting"));
}

#[test]
fn a_second_continued_link_does_not_take_the_status_of_the_first() {
    let (host, _) = link_host();
    host.resume_progress_with_id([1; 32], Some("first".into()), progress(1, 2));

    host.resume_progress_with_id([2; 32], Some("second".into()), progress(1, 4));
    host.resume_ended_with_id(&[2; 32]);

    let status = host.status().expect("still the first");
    assert_eq!(status.new_device_name.as_deref(), Some("first"));
    assert_eq!(status.progress, Some(progress(1, 2)));

    host.resume_ended_with_id(&[1; 32]);
    host.resume_progress_with_id([2; 32], Some("second".into()), progress(2, 4));

    let status = host.status().expect("the second now");
    assert_eq!(status.new_device_name.as_deref(), Some("second"));
}

#[test]
fn a_continuation_does_not_replace_a_shown_code() {
    let (host, _) = link_host();
    *host.shared.slot() = Slot::CodeShown {
        id: 1,
        cancel: CancellationToken::new(),
    };

    host.resume_progress(None, progress(1, 2));

    assert_eq!(
        host.status().expect("status").stage,
        LinkingStage::CodeShown
    );
}
