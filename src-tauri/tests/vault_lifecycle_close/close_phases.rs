//! The phases of the close protocol: effects, ordering, the end request and the forced end.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn close_returns_at_once_while_work_never_finishes_and_the_operation_slot_is_held() {
    let session = Session::active();
    // The old failure: `close_instance` took the operation slot and was refused while a turn held it.
    let _operation = session.chat.acquire_operation().expect("take the slot");
    session
        .gate
        .spawn(std::future::pending::<()>())
        .expect("open gate");
    let context = session.context(ClosePolicy::Exit);

    let started = Instant::now();
    let first = begin_close(&context);

    assert!(first);
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "phase 1 returned in {:?}",
        started.elapsed()
    );
    // Phase 2 ends the process even though the task never finished.
    assert_eq!(
        finish_close(&context).await,
        DrainOutcome::DrainedAfterAbort
    );
    session.recorder.wait_for("end:Exit");
}

#[tokio::test]
async fn a_second_close_repeats_no_effect() {
    let session = Session::active();
    let context = session.context(ClosePolicy::Exit);

    assert!(begin_close(&context));
    assert!(
        !begin_close(&context),
        "the repeat reports it changed nothing"
    );
    assert!(!begin_close(&context));

    assert_eq!(
        session.recorder.events(),
        vec!["page".to_string(), format!("announce:{VAULT}")]
    );
}

#[tokio::test]
async fn phase_one_runs_its_effects_once_and_in_order() {
    let session = Session::active();
    // A turn is running: its slot holds a live token.
    let turn = CancellationToken::new();
    let _permit = session
        .chat
        .begin_turn(uuid::Uuid::new_v4(), None, turn.clone())
        .expect("the turn gets its slot");
    *session.recorder.turn_token.lock().unwrap() = Some(turn);
    let context = session.context(ClosePolicy::Exit);

    assert!(begin_close(&context));

    let page = session.recorder.probe("page");
    assert!(page.gate_closing, "the gate shut before the page changed");
    assert!(
        page.gate_token_fired,
        "the token fired before the page changed"
    );
    assert!(
        page.turn_token_fired,
        "the turn was cancelled before the page changed"
    );
    assert_eq!(
        session.recorder.events(),
        vec!["page".to_string(), format!("announce:{VAULT}")],
        "the page changes first, then the list-changed event"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_end_is_requested_once_and_the_forced_end_follows_once_for_every_outcome() {
    for (outcome, policy) in [
        (DrainOutcome::Drained, ClosePolicy::Relaunch),
        (DrainOutcome::DrainedAfterAbort, ClosePolicy::Exit),
        (DrainOutcome::Stuck, ClosePolicy::Relaunch),
    ] {
        let session = Session::active();
        let mut held = None;
        match outcome {
            DrainOutcome::Drained => {}
            DrainOutcome::DrainedAfterAbort => {
                session
                    .gate
                    .spawn(async {
                        loop {
                            tokio::time::sleep(Duration::from_millis(5)).await;
                        }
                    })
                    .expect("open gate");
            }
            DrainOutcome::Stuck => {
                held = Some(hold_on_a_thread(
                    session.gate.tracker_token().expect("gate"),
                ));
            }
        }
        let context = session.context(policy);
        assert!(begin_close(&context));

        assert_eq!(finish_close(&context).await, outcome, "{outcome:?}");

        let end = format!("end:{policy:?}");
        let force = format!("force:{policy:?}");
        session.recorder.wait_for(&force);
        // Outlast the outer deadline, which shares the forced end and must not run it twice.
        std::thread::sleep(TIMINGS.total + TIMINGS.grace + Duration::from_millis(150));
        let events = session.recorder.events();
        assert_eq!(
            &events[..2],
            &["page".to_string(), format!("announce:{VAULT}")],
            "{outcome:?}: phase-one effects must stay first"
        );
        // At the total deadline, the phase-one safety timer and the post-end grace timer can
        // become runnable together. Their callbacks must each run once, but their order is not
        // observable or guaranteed under scheduler contention.
        assert_eq!(events.len(), 4, "{outcome:?}: exactly two end effects");
        assert_eq!(
            events[2..].iter().filter(|event| *event == &end).count(),
            1,
            "{outcome:?}: one end request"
        );
        assert_eq!(
            events[2..].iter().filter(|event| *event == &force).count(),
            1,
            "{outcome:?}: one forced end"
        );
        if let Some((release, thread)) = held {
            release.send(()).expect("release");
            thread.join().expect("thread ends");
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_forced_end_also_covers_a_close_whose_second_phase_never_runs() {
    let session = Session::active();
    let context = session.context(ClosePolicy::Exit);

    // Only phase 1: as if the runtime were blocked and the background task never got to run.
    assert!(begin_close(&context));

    session.recorder.wait_for("force:Exit");
    assert!(
        !session.recorder.events().contains(&"end:Exit".to_string()),
        "the normal end was never requested"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_database_is_dropped_after_every_clone_and_before_the_end() {
    let session = Session::active();
    let clone = session.app_state.database().expect("a tracked handle");
    let context = session.context(ClosePolicy::Exit);
    assert!(begin_close(&context));
    // The work that holds the clone finishes inside the cooperative window.
    let finished = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        drop(clone);
    });

    let outcome = finish_close(&context).await;
    finished.join().expect("work ends");

    assert_eq!(outcome, DrainOutcome::Drained);
    assert_eq!(
        session.recorder.probe("end").database_refs,
        0,
        "the database was gone when the end was requested"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_clone_that_outlives_the_limit_keeps_the_database_but_not_the_state() {
    let session = Session::active();
    let clone = session.app_state.database().expect("a tracked handle");
    let (release, thread) = hold_on_a_thread(clone);
    let context = session.context(ClosePolicy::Exit);
    assert!(begin_close(&context));

    let outcome = finish_close(&context).await;

    assert_eq!(outcome, DrainOutcome::Stuck);
    assert_eq!(
        session.recorder.probe("end").database_refs,
        1,
        "only the stuck clone still refers to it; the state let go"
    );
    assert!(
        session.app_state.database().is_err(),
        "nothing can reach the vault any more"
    );
    release.send(()).expect("release");
    thread.join().expect("thread ends");
}
