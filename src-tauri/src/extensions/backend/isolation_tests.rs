//! One backend's failure touches nobody else (spec 110, SC-004, acceptance 3.4): a component that
//! traps, loops, grows without end or floods the queue leaves another extension's backend, and
//! its own next call, working.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::error::InvocationError;
use super::limits::RunBounds;
use super::test_support::{setup, Setup};
use super::{fixtures, run_call};

fn go() -> Value {
    json!({"operation": "go"})
}

fn short() -> RunBounds {
    RunBounds {
        wall_clock: Duration::from_millis(300),
        memory_bytes: 2 * 1024 * 1024,
        fuel: u64::MAX / 2,
        ..RunBounds::DEFAULT
    }
}

/// The other extension, with an echo backend, in the same vault and host.
fn bystander(s: &Setup) -> crate::extensions::bridge::dispatch::CallContext {
    let id = s.install_backend(8, "bystander", &fixtures::echo());
    s.ctx_of(id)
}

fn assert_bystander_works(ctx: &crate::extensions::bridge::dispatch::CallContext) {
    let start = Instant::now();
    let outcome = run_call(ctx, &go(), &RunBounds::DEFAULT);
    assert!(
        outcome.is_ok(),
        "the other extension is served: {outcome:?}"
    );
    assert!(start.elapsed() < Duration::from_secs(5), "and not held up");
}

#[test]
fn a_trapping_backend_does_not_touch_another_extension() {
    let s = setup(&fixtures::traps());
    let other = bystander(&s);
    for _ in 0..3 {
        assert!(matches!(
            run_call(&s.ctx, &go(), &RunBounds::DEFAULT),
            Err(InvocationError::BackendFailure(_))
        ));
        assert_bystander_works(&other);
    }
}

#[test]
fn a_looping_backend_is_stopped_while_another_extension_is_served() {
    let s = setup(&fixtures::forever());
    let other = bystander(&s);
    std::thread::scope(|scope| {
        let looping = scope.spawn(|| run_call(&s.ctx, &go(), &short()));
        std::thread::sleep(Duration::from_millis(50));
        assert_bystander_works(&other);
        assert_eq!(
            looping.join().expect("thread"),
            Err(InvocationError::Timeout)
        );
    });
    assert_bystander_works(&other);
}

#[test]
fn a_backend_that_grows_until_refused_does_not_touch_another_extension() {
    let s = setup(&fixtures::grow());
    let other = bystander(&s);
    for _ in 0..5 {
        assert_eq!(
            run_call(&s.ctx, &go(), &RunBounds::DEFAULT),
            Err(InvocationError::OutOfMemory)
        );
        assert_bystander_works(&other);
    }
}

#[test]
fn an_extension_that_floods_the_queue_does_not_keep_another_out() {
    let s = setup(&fixtures::forever());
    let other = bystander(&s);
    std::thread::scope(|scope| {
        // Many calls of one extension: two run (its share), four wait, the rest are told busy.
        let flood: Vec<_> = (0..12)
            .map(|_| scope.spawn(|| run_call(&s.ctx, &go(), &short())))
            .collect();
        std::thread::sleep(Duration::from_millis(80));
        assert_bystander_works(&other);
        let outcomes: Vec<_> = flood
            .into_iter()
            .map(|h| h.join().expect("thread"))
            .collect();
        assert!(
            outcomes
                .iter()
                .all(|o| matches!(o, Err(InvocationError::Timeout | InvocationError::Busy))),
            "every call ended with a typed error: {outcomes:?}"
        );
        assert!(outcomes.iter().any(|o| *o == Err(InvocationError::Busy)));
    });
    assert_bystander_works(&other);
}
