//! Every bound of an invocation holds (spec 110, FR-009 to FR-012): the wall clock, the fuel,
//! the memory and the cost of host calls, each with short bounds so the tests are quick.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::clock::InvocationClock;
use super::error::InvocationError;
use super::fixtures::{self, Recording};
use super::invoke::run;
use super::limits::{QueueBounds, RunBounds};
use super::runtime::BackendRuntime;
use super::test_support::{bundle, setup_bundle};

fn short() -> RunBounds {
    RunBounds {
        wall_clock: Duration::from_millis(200),
        memory_bytes: 2 * 1024 * 1024,
        fuel: 5_000_000,
        ..RunBounds::DEFAULT
    }
}

/// Run a fixture; `deadline` is how long from now the wall clock allows.
fn go(
    runtime: &BackendRuntime,
    component: &[u8],
    bounds: &RunBounds,
    deadline: Duration,
) -> Result<Value, InvocationError> {
    let prepared = runtime
        .prepare(component)
        .expect("a component of the world");
    let bridge = Recording {
        calls: Arc::new(Mutex::new(Vec::new())),
        answer: Ok("{}".to_owned()),
    };
    run(
        &prepared,
        Box::new(bridge),
        bounds,
        &Arc::new(InvocationClock::new(Instant::now() + deadline)),
        &Arc::new(AtomicBool::new(false)),
        "op",
        &json!(null),
    )
}

#[test]
fn a_loop_that_never_ends_is_stopped_by_the_wall_clock_and_another_call_goes_on() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    // Plenty of fuel, so the clock is what ends it.
    let bounds = RunBounds {
        fuel: u64::MAX / 2,
        ..short()
    };
    std::thread::scope(|scope| {
        let looping = scope.spawn(|| {
            let start = Instant::now();
            let outcome = go(&runtime, &fixtures::forever(), &bounds, bounds.wall_clock);
            (outcome, start.elapsed())
        });
        std::thread::sleep(Duration::from_millis(30));
        let other = go(
            &runtime,
            &fixtures::echo(),
            &RunBounds::DEFAULT,
            Duration::from_secs(30),
        );
        assert!(
            other.is_ok(),
            "another call works while one loops: {other:?}"
        );
        let (outcome, elapsed) = looping.join().expect("thread");
        assert_eq!(outcome, Err(InvocationError::Timeout));
        assert!(
            elapsed < bounds.wall_clock + Duration::from_secs(1),
            "{elapsed:?}"
        );
    });
}

#[test]
fn a_loop_with_the_clock_far_away_runs_out_of_fuel() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let outcome = go(
        &runtime,
        &fixtures::forever(),
        &short(),
        Duration::from_secs(60),
    );
    assert_eq!(outcome, Err(InvocationError::OutOfCpu));
}

#[test]
fn growing_memory_past_the_bound_is_out_of_memory_and_leaves_nothing_behind() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let outcome = go(
        &runtime,
        &fixtures::grow(),
        &short(),
        Duration::from_secs(30),
    );
    assert_eq!(outcome, Err(InvocationError::OutOfMemory));
    assert!(go(
        &runtime,
        &fixtures::echo(),
        &short(),
        Duration::from_secs(30)
    )
    .is_ok());
    // Each growth ends and frees its store: fifty in a row all refuse the same way.
    for _ in 0..50 {
        let outcome = go(
            &runtime,
            &fixtures::grow(),
            &short(),
            Duration::from_secs(30),
        );
        assert_eq!(outcome, Err(InvocationError::OutOfMemory));
    }
}

#[test]
fn a_loop_of_cheap_host_calls_ends_by_fuel_or_by_the_clock() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let bounds = short();
    let start = Instant::now();
    let outcome = go(
        &runtime,
        &fixtures::calls_host_in_loop("extension_get_info", "{}"),
        &bounds,
        bounds.wall_clock,
    );
    assert!(
        matches!(
            outcome,
            Err(InvocationError::OutOfCpu | InvocationError::Timeout)
        ),
        "{outcome:?}"
    );
    assert!(start.elapsed() < bounds.wall_clock + Duration::from_secs(1));
}

#[test]
fn a_host_call_the_fuel_cannot_pay_for_is_not_dispatched() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let bounds = RunBounds {
        fuel: 100_000,
        host_call_fuel: 1_000_000,
        ..short()
    };
    let prepared = runtime
        .prepare(&fixtures::calls_host("extension_get_info", "{}"))
        .expect("a component of the world");
    let calls = Arc::new(Mutex::new(Vec::new()));
    let bridge = Recording {
        calls: calls.clone(),
        answer: Ok("{}".to_owned()),
    };
    let outcome = run(
        &prepared,
        Box::new(bridge),
        &bounds,
        &Arc::new(InvocationClock::new(
            Instant::now() + Duration::from_secs(30),
        )),
        &Arc::new(AtomicBool::new(false)),
        "op",
        &json!(null),
    );
    assert_eq!(outcome, Err(InvocationError::OutOfCpu));
    assert!(
        calls.lock().expect("lock").is_empty(),
        "the bridge was never reached"
    );
}

#[test]
fn a_call_whose_wall_clock_is_already_over_does_not_run() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let outcome = go(&runtime, &fixtures::echo(), &short(), Duration::ZERO);
    assert_eq!(outcome, Err(InvocationError::Timeout));
}

// A request in the manifest changes no limit in phase 1 (spec 110, FR-015, acceptance 4.5).

const REQUESTING: &str = r#"{"component":"backend/backend.wasm","world":"haex:backend@0.1.0","resources":{"wallClockMs":600000,"memoryMiB":4096,"fuel":9007199254740991}}"#;

#[test]
fn an_extension_that_asks_for_more_still_runs_under_the_hosts_bounds() {
    let forever = setup_bundle(&bundle(&fixtures::forever(), Some(REQUESTING), "{}"));
    let outcome = super::run_call(
        &forever.ctx,
        &json!({"operation": "go"}),
        &RunBounds {
            fuel: u64::MAX / 2,
            ..short()
        },
    );
    assert_eq!(
        outcome,
        Err(InvocationError::Timeout),
        "the host's clock, not the request"
    );

    let grow = setup_bundle(&bundle(&fixtures::grow(), Some(REQUESTING), "{}"));
    let outcome = super::run_call(&grow.ctx, &json!({"operation": "go"}), &short());
    assert_eq!(
        outcome,
        Err(InvocationError::OutOfMemory),
        "the host's memory, not the request"
    );
}
