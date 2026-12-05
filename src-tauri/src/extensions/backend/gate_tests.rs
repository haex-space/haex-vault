use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::*;

fn id() -> Uuid {
    Uuid::new_v4()
}

fn enter(gate: &Gate, extension: Uuid) -> Entered {
    gate.enter(extension, Instant::now() + Duration::from_secs(10), 4, 32)
        .expect("entered")
}

fn wait_until(condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(10), "waited too long");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn with_no_call_running_the_change_runs_at_once_and_returns_its_value() {
    let gate = Gate::default();
    let start = Instant::now();
    assert_eq!(gate.cancel_and_drain(id(), || 7), 7);
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_running_call_is_told_to_stop_and_the_change_waits_until_it_left() {
    let gate = Arc::new(Gate::default());
    let extension = id();
    let entered = Arc::new(AtomicBool::new(false));
    let left = Arc::new(AtomicBool::new(false));
    let saw_cancel = Arc::new(AtomicBool::new(false));
    let call = {
        let (gate, entered, left, saw_cancel) = (
            gate.clone(),
            entered.clone(),
            left.clone(),
            saw_cancel.clone(),
        );
        std::thread::spawn(move || {
            let inside = enter(&gate, extension);
            entered.store(true, Ordering::Release);
            // A call that never ends by itself, as `forever` does, until the gate says so.
            while !inside.cancel().load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(2));
            }
            saw_cancel.store(true, Ordering::Release);
            std::thread::sleep(Duration::from_millis(50));
            left.store(true, Ordering::Release);
        })
    };
    wait_until(|| entered.load(Ordering::Acquire));
    let left_when_applied = gate.cancel_and_drain(extension, || left.load(Ordering::Acquire));
    assert!(saw_cancel.load(Ordering::Acquire), "the call saw the flag");
    assert!(left_when_applied, "the change ran only after the call left");
    call.join().expect("the call thread");
}

#[test]
fn a_call_that_arrives_during_the_change_is_cancelled() {
    let gate = Arc::new(Gate::default());
    let extension = id();
    let state = Arc::new(AtomicUsize::new(0));
    let applying = Arc::new(AtomicBool::new(false));
    let late = {
        let (gate, state, applying) = (gate.clone(), state.clone(), applying.clone());
        std::thread::spawn(move || {
            wait_until(|| applying.load(Ordering::Acquire));
            let outcome = gate.enter(extension, Instant::now() + Duration::from_secs(10), 4, 32);
            (outcome.err(), state.load(Ordering::Acquire))
        })
    };
    gate.cancel_and_drain(extension, || {
        applying.store(true, Ordering::Release);
        // Until the late call is waiting at the gate, not for a time that a slow machine can miss.
        wait_until(|| gate.of(extension).state().waiting == 1);
        state.store(2, Ordering::Release);
    });
    assert_eq!(
        late.join().expect("the late call"),
        (Some(InvocationError::Cancelled), 2)
    );
}

#[test]
fn gate_waiters_share_the_device_wide_admission_limit() {
    let gate = Arc::new(Gate::default());
    let (a, b) = (id(), id());
    let waiting = gate.cancel_and_drain(a, || {
        let waiter = {
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                gate.enter(a, Instant::now() + Duration::from_secs(10), 4, 1)
            })
        };
        wait_until(|| gate.of(a).state().waiting == 1);
        gate.cancel_and_drain(b, || {
            assert_eq!(
                gate.enter(b, Instant::now() + Duration::from_secs(10), 4, 1)
                    .err(),
                Some(InvocationError::Busy),
                "a waiter for another extension cannot exceed the device budget"
            );
            assert_eq!(*gate.waiting_device.lock().expect("waiting count"), 1);
        });
        waiter
    });
    assert_eq!(
        waiting.join().expect("waiter thread").err(),
        Some(InvocationError::Cancelled)
    );
}

#[test]
fn the_flag_is_clear_again_and_another_extension_is_not_touched() {
    let gate = Gate::default();
    let (a, b) = (id(), id());
    let other = enter(&gate, b);
    gate.cancel_and_drain(a, || {
        assert!(
            !other.cancel().load(Ordering::Acquire),
            "b was not cancelled"
        );
    });
    assert!(!enter(&gate, a).cancel().load(Ordering::Acquire));
}

#[test]
fn a_panic_in_the_change_does_not_close_the_extension_for_good() {
    let gate = Arc::new(Gate::default());
    let extension = id();
    let failed = {
        let gate = gate.clone();
        std::thread::spawn(move || gate.cancel_and_drain(extension, || panic!("the change failed")))
            .join()
    };
    assert!(failed.is_err());
    let _inside = enter(&gate, extension);
}
