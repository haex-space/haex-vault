//! The validity of a message (contracts/protocol.md, tasks T006): the maxima per type, the order
//! of the checks, and each boundary to the millisecond.

use serde_json::json;

use super::super::limits::MAX_SEALED_BYTES;
use super::*;

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;

const NOW: i64 = 1_000_000_000_000;

fn policy() -> Policy {
    Policy::default()
}

fn envelope(kind: MessageType, issued: i64, expires: i64) -> Envelope {
    Envelope::new(None, 1, kind, issued, expires, json!({}))
}

fn verdict(kind: MessageType, issued: i64, expires: i64, now: i64) -> Result<(), Reason> {
    check(&envelope(kind, issued, expires), kind, now, &policy())
}

#[test]
fn the_defaults_are_the_specs() {
    let p = Policy::default();
    assert_eq!(p.start_validity_ms, 10 * MIN);
    assert_eq!(p.skew_tolerance_ms, 2 * MIN);
}

#[test]
fn the_maximum_depends_on_the_type() {
    for kind in [
        MessageType::Created,
        MessageType::State,
        MessageType::Step,
        MessageType::Request,
        MessageType::Answered,
        MessageType::Closed,
        MessageType::Result,
    ] {
        assert_eq!(max_validity_ms(kind, &policy()), 30 * DAY, "{kind:?}");
    }
    for kind in [
        MessageType::Answer,
        MessageType::Instruction,
        MessageType::Interrupt,
        MessageType::Stop,
        MessageType::History,
        MessageType::Output,
        MessageType::List,
        MessageType::ResultHistory,
    ] {
        assert_eq!(max_validity_ms(kind, &policy()), DAY, "{kind:?}");
    }
    assert_eq!(max_validity_ms(MessageType::Start, &policy()), 10 * MIN);
}

#[test]
fn the_start_maximum_follows_the_hosts_setting() {
    let short = Policy {
        start_validity_ms: 5 * MIN,
        ..Policy::default()
    };
    assert_eq!(max_validity_ms(MessageType::Start, &short), 5 * MIN);
    let at = |validity, p: &Policy| {
        let e = envelope(MessageType::Start, NOW, NOW + validity);
        check(&e, MessageType::Start, NOW, p)
    };
    assert_eq!(at(5 * MIN, &short), Ok(()));
    assert_eq!(at(6 * MIN, &short), Err(Reason::ValidityTooLong));
    assert_eq!(at(10 * MIN, &policy()), Ok(()));
    assert_eq!(at(10 * MIN + 1, &policy()), Err(Reason::ValidityTooLong));
}

#[test]
fn a_message_is_accepted_up_to_expiry_plus_the_tolerance_and_not_a_millisecond_longer() {
    let (issued, expires) = (NOW - HOUR, NOW - HOUR + DAY);
    let kind = MessageType::Answer;
    let tolerance = policy().skew_tolerance_ms;
    assert_eq!(verdict(kind, issued, expires, expires), Ok(()));
    assert_eq!(verdict(kind, issued, expires, expires + tolerance), Ok(()));
    assert_eq!(
        verdict(kind, issued, expires, expires + tolerance + 1),
        Err(Reason::Expired)
    );
}

#[test]
fn a_message_issued_ahead_of_the_clock_is_skew_beyond_the_tolerance() {
    let kind = MessageType::Answer;
    let tolerance = policy().skew_tolerance_ms;
    assert_eq!(
        verdict(kind, NOW + tolerance, NOW + tolerance + HOUR, NOW),
        Ok(())
    );
    assert_eq!(
        verdict(kind, NOW + tolerance + 1, NOW + tolerance + HOUR, NOW),
        Err(Reason::ClockSkew)
    );
}

#[test]
fn a_validity_longer_than_the_maximum_is_refused_whatever_the_expiry_says() {
    assert_eq!(verdict(MessageType::Answer, NOW, NOW + DAY, NOW), Ok(()));
    assert_eq!(
        verdict(MessageType::Answer, NOW, NOW + DAY + 1, NOW),
        Err(Reason::ValidityTooLong)
    );
    assert_eq!(verdict(MessageType::Step, NOW, NOW + 30 * DAY, NOW), Ok(()));
    assert_eq!(
        verdict(MessageType::Step, NOW, NOW + 30 * DAY + 1, NOW),
        Err(Reason::ValidityTooLong)
    );
    // A start asked to be valid for a year.
    assert_eq!(
        verdict(MessageType::Start, NOW, NOW + 365 * DAY, NOW),
        Err(Reason::ValidityTooLong)
    );
}

#[test]
fn the_checks_run_in_the_order_skew_expired_too_long() {
    let kind = MessageType::Answer;
    // Ahead of the clock and too long: skew first.
    assert_eq!(
        verdict(kind, NOW + HOUR, NOW + HOUR + 2 * DAY, NOW),
        Err(Reason::ClockSkew)
    );
    // Expired and too long: expired first.
    assert_eq!(
        verdict(kind, NOW - 10 * DAY, NOW - HOUR, NOW),
        Err(Reason::Expired)
    );
}

#[test]
fn the_check_keeps_no_state_so_a_clock_that_moves_back_is_only_another_now() {
    let kind = MessageType::Answer;
    let (issued, expires) = (NOW, NOW + HOUR);
    assert_eq!(
        verdict(kind, issued, expires, expires + 3 * MIN),
        Err(Reason::Expired)
    );
    // The same message with the clock set back to before its expiry reads as valid again: the
    // nonce store, not this function, is what stops an accepted message from being taken twice.
    assert_eq!(verdict(kind, issued, expires, expires - 3 * MIN), Ok(()));
}

#[test]
fn the_sealed_limit_is_the_chats_wrap_limit() {
    // The order of the sizes is checked when the constants are compiled (`limits.rs`).
    assert_eq!(MAX_SEALED_BYTES, 60 * 1024);
}
