//! The validity window, replay protection and the high water mark of the intake.

use super::*;

#[test]
fn the_validity_is_checked_in_the_order_skew_expired_too_long() {
    let rig = rig();
    let now = rig.clock.now();
    let envelope = |issued: i64, expires: i64| {
        Envelope::new(
            Some(SESSION),
            1,
            MessageType::Stop,
            issued,
            expires,
            json!({}),
        )
    };
    let ahead = now + DEFAULT_SKEW_TOLERANCE_MS + 1;
    assert_eq!(
        rig.send(&envelope(ahead, ahead + MINUTE_MS)),
        refused(Reason::ClockSkew, 1)
    );
    assert_eq!(
        rig.send(&envelope(now - 2 * DAY_MS, now - DAY_MS)),
        refused(Reason::Expired, 2)
    );
    assert_eq!(
        rig.send(&envelope(now, now + DAY_MS + 1)),
        refused(Reason::ValidityTooLong, 3)
    );
    let start = Envelope::new(
        None,
        1,
        MessageType::Start,
        now,
        now + DEFAULT_START_VALIDITY_MS + 1,
        json!({"project": "git:example.org/a/b", "agent": "claude", "prompt": "go", "worktree": false}),
    );
    assert_eq!(rig.send(&start), refused(Reason::ValidityTooLong, 4));
    assert_eq!(rig.stop.calls(), 0);
}

#[test]
fn a_nonce_that_was_used_is_a_replay_but_another_sender_may_use_it() {
    let rig = rig_with(
        Stub::answering(|| Reply::Accepted(None)),
        HostConfig::new(3)
            .accept_controller(controller())
            .accept_controller(stranger()),
    );
    let command = rig.envelope(MessageType::Stop, json!({}));
    assert!(matches!(
        rig.send(&command),
        Received::Answered {
            outcome: Outcome::Accepted,
            ..
        }
    ));
    assert_eq!(rig.send(&command), refused(Reason::Replay, 2));
    assert_eq!(rig.stop.calls(), 1, "the effect ran once");

    let other = TestSeal::new(stranger());
    let sealed = rig.seal_from(&other, &command);
    assert!(matches!(
        rig.intake.receive(&sealed).expect("receive"),
        Received::Answered {
            outcome: Outcome::Accepted,
            ..
        }
    ));
}

#[test]
fn only_the_first_copy_of_a_used_nonce_is_answered_and_logged() {
    let rig = rig();
    let command = rig.envelope(MessageType::Stop, json!({}));
    rig.send(&command);
    assert_eq!(rig.send(&command), refused(Reason::Replay, 2));
    let rows = rig.store.command_log().expect("log").len();

    for _ in 0..3 {
        assert_eq!(rig.send(&command), Received::Dropped(Dropped::Replay));
    }
    assert_eq!(
        rig.results_for(&controller()).len(),
        2,
        "no result per copy"
    );
    assert_eq!(
        rig.store.command_log().expect("log").len(),
        rows,
        "no log row per copy"
    );
    assert_eq!(rig.stop.calls(), 1);
}

#[test]
fn a_replay_is_refused_also_after_the_host_restarted() {
    let rig = rig();
    let command = rig.envelope(MessageType::Stop, json!({}));
    rig.send(&command);

    let dir_path = rig._dir.path().join("host.db");
    let reopened = Arc::new(Store::open(&dir_path, DEFAULT_SKEW_TOLERANCE_MS).expect("reopen"));
    let mut intake = Intake::new(
        reopened,
        Arc::new(TestSeal::new(host_key())),
        rig.clock.clock(),
        HostConfig::new(3).accept_controller(controller()),
    )
    .expect("intake");
    intake.register(MessageType::Stop, Stub::answering(|| Reply::Accepted(None)));
    let sealed = rig.seal_from(&rig.controller_seal, &command);
    // The first store is still open in `rig`; SQLite serialises the two connections.
    assert_eq!(
        intake.receive(&sealed).expect("receive"),
        refused(Reason::Replay, 2)
    );
}

#[test]
fn the_intake_raises_the_high_water_mark_at_each_command() {
    let rig = rig();
    rig.send(&rig.envelope(MessageType::Stop, json!({})));
    assert_eq!(rig.store.time_high_water_ms().expect("mark"), START);
    rig.clock.advance(5 * MINUTE_MS);
    rig.send(&rig.envelope(MessageType::Stop, json!({})));
    assert_eq!(
        rig.store.time_high_water_ms().expect("mark"),
        START + 5 * MINUTE_MS
    );
}

#[test]
fn a_clock_that_jumped_back_cannot_make_an_expired_message_current() {
    let rig = rig();
    let old = rig.envelope(MessageType::Stop, json!({}));
    // A day passes, the host sees a command, then its clock falls back to the time of `old`.
    rig.clock.advance(DAY_MS + MINUTE_MS);
    rig.send(&rig.envelope(MessageType::Stop, json!({})));
    rig.clock.set(START);

    let late = Envelope::new(
        Some(SESSION),
        2,
        MessageType::Stop,
        old.issued_at,
        old.expires_at,
        json!({}),
    );
    assert_eq!(rig.send(&late), refused(Reason::Expired, 2));
}

#[test]
fn a_command_refused_for_clock_skew_spends_its_nonce_and_its_later_copy_is_a_replay() {
    let rig = rig();
    let now = rig.clock.now();
    let ahead = now + DEFAULT_SKEW_TOLERANCE_MS + MINUTE_MS;
    let command = Envelope::new(
        Some(SESSION),
        1,
        MessageType::Stop,
        ahead,
        ahead + MINUTE_MS,
        json!({}),
    );
    assert_eq!(rig.send(&command), refused(Reason::ClockSkew, 1));

    // The host clock catches up: the command would now be in range.
    rig.clock.advance(2 * MINUTE_MS);
    assert_eq!(rig.send(&command), refused(Reason::Replay, 2));
    assert_eq!(rig.stop.calls(), 0, "the copy starts nothing");
}
