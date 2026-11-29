use super::*;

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
        cancel: CancellationToken::new(),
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
