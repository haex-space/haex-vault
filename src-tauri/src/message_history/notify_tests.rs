//! Tests of the throttle of `haex:message-history-appended` (spec 117 T008, contracts/events.md).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use super::Gate;

const WINDOW: Duration = Duration::from_millis(200);

fn counting_gate() -> (Gate, Arc<AtomicUsize>) {
    let sent = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&sent);
    let gate = Gate::new(WINDOW, move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    (gate, sent)
}

fn after_the_window() {
    thread::sleep(WINDOW + WINDOW / 2);
}

#[test]
fn the_first_append_after_a_quiet_window_sends_at_once() {
    let (gate, sent) = counting_gate();
    gate.appended();
    assert_eq!(sent.load(Ordering::SeqCst), 1, "sent at once");
    after_the_window();
    assert_eq!(
        sent.load(Ordering::SeqCst),
        1,
        "nothing more without a second append"
    );
    gate.appended();
    assert_eq!(
        sent.load(Ordering::SeqCst),
        2,
        "again at once after a quiet window"
    );
}

#[test]
fn appends_within_the_window_send_exactly_one_event_at_its_end() {
    let (gate, sent) = counting_gate();
    gate.appended();
    for _ in 0..20 {
        gate.appended();
    }
    assert_eq!(
        sent.load(Ordering::SeqCst),
        1,
        "only the first is sent at once"
    );
    after_the_window();
    assert_eq!(
        sent.load(Ordering::SeqCst),
        2,
        "one event at the end of the window"
    );
    after_the_window();
    assert_eq!(sent.load(Ordering::SeqCst), 2, "and no more");
}

#[test]
fn appends_from_several_threads_are_safe() {
    let (gate, sent) = counting_gate();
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
    after_the_window();
    assert_eq!(
        sent.load(Ordering::SeqCst),
        2,
        "one at once and one at the end of the window"
    );
}

#[test]
fn the_global_gate_without_an_app_does_nothing() {
    super::appended();
}
