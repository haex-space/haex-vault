//! Tests of the throttle of `haex:message-history-appended` (spec 117 T008, contracts/events.md).
//!
//! Events arrive on a channel, so a test waits for the one it expects instead of sleeping a
//! guessed time; a loaded machine can only make it wait longer. Only "no event follows" has to
//! wait out a quiet time, and a late timer cannot fail that.

use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use super::Gate;

const WINDOW: Duration = Duration::from_millis(200);
/// Longest wait for an event that must come; far above the window so a slow machine passes.
const PATIENCE: Duration = Duration::from_secs(10);

/// A gate whose events arrive on the channel, each with the time it was sent.
fn channel_gate(window: Duration) -> (Gate, Receiver<Instant>) {
    let (sender, events) = mpsc::channel();
    let gate = Gate::new(window, move || {
        let _ = sender.send(Instant::now());
    });
    (gate, events)
}

/// Every event that arrives until `quiet` passes without one.
fn drain_until_quiet(events: &Receiver<Instant>, quiet: Duration) -> Vec<Instant> {
    let mut seen = Vec::new();
    while let Ok(at) = events.recv_timeout(quiet) {
        seen.push(at);
    }
    seen
}

#[test]
fn the_first_append_after_a_quiet_window_sends_at_once() {
    let (gate, events) = channel_gate(WINDOW);
    gate.appended();
    assert!(
        events.try_recv().is_ok(),
        "the first append did not send at once"
    );
    let extra = drain_until_quiet(&events, WINDOW * 3);
    assert!(
        extra.is_empty(),
        "{} event(s) came without a second append",
        extra.len()
    );
    gate.appended();
    assert!(
        events.try_recv().is_ok(),
        "no event at once after a quiet window"
    );
}

#[test]
fn appends_within_the_window_send_exactly_one_event_at_its_end() {
    // A window the 20 calls below cannot outlast, even on a loaded machine.
    let window = Duration::from_secs(1);
    let (gate, events) = channel_gate(window);
    gate.appended();
    let first = events.try_recv().expect("the first append sends at once");
    for _ in 0..20 {
        gate.appended();
    }
    assert!(
        events.try_recv().is_err(),
        "an append within the window sent at once"
    );
    let trailing = events
        .recv_timeout(PATIENCE)
        .expect("no event at the end of the window");
    assert!(
        trailing.duration_since(first) >= window / 2,
        "the trailing event came {:?} after the first, long before the window of {window:?} ended",
        trailing.duration_since(first)
    );
    let extra = drain_until_quiet(&events, window * 2);
    assert!(
        extra.is_empty(),
        "{} event(s) after the trailing one",
        extra.len()
    );
}

#[test]
fn appends_from_several_threads_are_safe() {
    let (gate, events) = channel_gate(WINDOW);
    let gate = Arc::new(gate);
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let gate = Arc::clone(&gate);
            thread::spawn(move || {
                for _ in 0..50 {
                    gate.appended();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("an appending thread");
    }
    // How many events the workers cause depends on when each one started; what must hold is that
    // some come, none closer than the window allows, and that the gate is not stuck afterwards.
    let seen = drain_until_quiet(&events, WINDOW * 3);
    assert!(!seen.is_empty(), "no event for 400 appends");
    for pair in seen.windows(2) {
        assert!(
            pair[1].duration_since(pair[0]) >= WINDOW / 2,
            "two events {:?} apart with a window of {WINDOW:?} ({} events)",
            pair[1].duration_since(pair[0]),
            seen.len()
        );
    }
    gate.appended();
    assert!(
        events.recv_timeout(PATIENCE).is_ok(),
        "the gate sent nothing for an append after the workers finished (stuck timer?)"
    );
}

#[test]
fn the_global_gate_without_an_app_does_nothing() {
    super::appended();
}
