use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::*;
use crate::extensions::backend::fixtures::{self, Recording};
use crate::extensions::backend::limits::QueueBounds;
use crate::extensions::backend::runtime::BackendRuntime;

fn run_with(
    component: &[u8],
    bounds: &RunBounds,
    payload: &Value,
) -> (Result<Value, InvocationError>, Vec<(String, String)>) {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    run_on(&runtime, component, bounds, payload)
}

fn run_on(
    runtime: &BackendRuntime,
    component: &[u8],
    bounds: &RunBounds,
    payload: &Value,
) -> (Result<Value, InvocationError>, Vec<(String, String)>) {
    let prepared = runtime
        .prepare(component)
        .expect("a component of the world");
    let calls = Arc::new(Mutex::new(Vec::new()));
    let bridge = Recording {
        calls: calls.clone(),
        answer: Ok("{}".to_owned()),
    };
    let result = run(
        &prepared,
        Box::new(bridge),
        bounds,
        &Arc::new(InvocationClock::new(
            Instant::now() + Duration::from_secs(30),
        )),
        &Arc::new(AtomicBool::new(false)),
        "op",
        payload,
    );
    let calls = calls.lock().expect("lock").clone();
    (result, calls)
}

#[test]
fn echo_answers_with_the_invocation_the_component_was_given() {
    let (result, _) = run_with(&fixtures::echo(), &RunBounds::DEFAULT, &json!({"a": 1}));
    assert_eq!(
        result,
        Ok(json!({"kind": "call", "name": "op", "payload": {"a": 1}}))
    );
}

#[test]
fn a_counter_does_not_remember_between_calls() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    for _ in 0..2 {
        let (result, _) = run_on(
            &runtime,
            &fixtures::counter(),
            &RunBounds::DEFAULT,
            &Value::Null,
        );
        assert_eq!(result, Ok(json!(1)));
    }
}

#[test]
fn an_err_of_the_component_is_a_backend_failure_with_its_message() {
    let (result, _) = run_with(
        &fixtures::returns_err("x"),
        &RunBounds::DEFAULT,
        &Value::Null,
    );
    assert_eq!(result, Err(InvocationError::BackendFailure("x".to_owned())));
}

#[test]
fn a_trap_is_a_backend_failure_and_the_next_call_still_works() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let (trapped, _) = run_on(
        &runtime,
        &fixtures::traps(),
        &RunBounds::DEFAULT,
        &Value::Null,
    );
    assert_eq!(
        trapped,
        Err(InvocationError::BackendFailure(
            "the backend stopped".to_owned()
        ))
    );
    let (echoed, _) = run_on(&runtime, &fixtures::echo(), &RunBounds::DEFAULT, &json!(1));
    assert!(echoed.is_ok());
}

#[test]
fn a_result_that_is_not_json_is_invalid() {
    let (result, _) = run_with(
        &fixtures::returns_text("not json"),
        &RunBounds::DEFAULT,
        &Value::Null,
    );
    assert_eq!(result, Err(InvocationError::InvalidResult));
}

#[test]
fn a_long_message_of_the_component_is_cut() {
    let (result, _) = run_with(
        &fixtures::returns_err(&"m".repeat(5_000)),
        &RunBounds::DEFAULT,
        &Value::Null,
    );
    let Err(InvocationError::BackendFailure(message)) = result else {
        panic!("a backend failure: {result:?}");
    };
    assert_eq!(message.len(), 1024);
}

#[test]
fn a_result_over_the_bound_is_too_large() {
    let bounds = RunBounds {
        max_result: 1024,
        ..RunBounds::DEFAULT
    };
    let text = format!("\"{}\"", "a".repeat(2048));
    let (result, _) = run_with(&fixtures::returns_text(&text), &bounds, &Value::Null);
    assert_eq!(result, Err(InvocationError::ResultTooLarge));
}

#[test]
fn a_payload_over_the_bound_is_refused_and_the_component_does_not_run() {
    let bounds = RunBounds {
        max_payload: 1024,
        ..RunBounds::DEFAULT
    };
    let payload = json!({ "text": "a".repeat(2048) });
    let (result, calls) = run_with(&fixtures::calls_host("m", "{}"), &bounds, &payload);
    assert!(
        matches!(result, Err(InvocationError::InvalidPayload(_))),
        "{result:?}"
    );
    assert!(calls.is_empty(), "the component was not run");
}

// The prompt rule of research R7.

fn refusal_json(code: u16) -> String {
    json!({"code": code, "message": "ask", "details": {"target": "notes"}}).to_string()
}

fn run_with_answer(
    component: &[u8],
    answer: Result<String, String>,
) -> Result<Value, InvocationError> {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let prepared = runtime
        .prepare(component)
        .expect("a component of the world");
    let bridge = Recording {
        calls: Arc::new(Mutex::new(Vec::new())),
        answer,
    };
    run(
        &prepared,
        Box::new(bridge),
        &RunBounds::DEFAULT,
        &Arc::new(InvocationClock::new(
            Instant::now() + Duration::from_secs(30),
        )),
        &Arc::new(AtomicBool::new(false)),
        "op",
        &Value::Null,
    )
}

fn permission(error: Result<Value, InvocationError>) -> (u16, Option<Value>) {
    match error {
        Err(InvocationError::Permission(error)) => (error.code.as_u16(), error.details),
        other => panic!("a permission error: {other:?}"),
    }
}

#[test]
fn a_prompt_met_by_a_backend_that_then_fails_ends_the_call_with_the_prompt() {
    // The host call answers 1004 and the component returns err.
    let component = fixtures::calls_host("extension_database_query", "{}");
    let outcome = run_with_answer(&component, Err(refusal_json(1004)));
    // The component returns the host's `err` as its own, so it ended in an error.
    assert_eq!(
        permission(outcome),
        (1004, Some(json!({"target": "notes"})))
    );
}

#[test]
fn a_denial_met_by_a_backend_that_then_fails_ends_the_call_with_the_denial() {
    let component = fixtures::calls_host("extension_database_query", "{}");
    let outcome = run_with_answer(&component, Err(refusal_json(1002)));
    assert_eq!(permission(outcome).0, 1002);
}

#[test]
fn a_prompt_goes_ahead_of_a_bound_the_backend_then_ran_into() {
    // A backend that retries a refused call until its fuel is gone: the caller learns of the
    // missing permission, which is what it can act on, and repeats after the answer.
    let bounds = RunBounds {
        fuel: 5_000_000,
        ..RunBounds::DEFAULT
    };
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let prepared = runtime
        .prepare(&fixtures::calls_host_in_loop(
            "extension_database_query",
            "{}",
        ))
        .expect("a component of the world");
    let bridge = Recording {
        calls: Arc::new(Mutex::new(Vec::new())),
        answer: Err(refusal_json(1004)),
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
        &Value::Null,
    );
    assert_eq!(permission(outcome).0, 1004);
}

#[test]
fn the_first_refusal_wins() {
    let component = fixtures::calls_host_twice(("a", "{}"), ("b", "{}"));
    let outcome = run_with_answer(&component, Err(refusal_json(1004)));
    assert_eq!(permission(outcome).0, 1004);
}

#[test]
fn a_result_stands_although_a_host_call_raised_the_prompt() {
    // The component calls the host (the host answers 1004) and ignores it: it returns its own ok.
    // A component that returns its own result after a refused call is the echo with a host call
    // in front, which `calls_host_twice` does not give; the unrefused second answer is the result.
    let component = fixtures::calls_host_twice(("first", "{}"), ("second", "{}"));
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let prepared = runtime.prepare(&component).expect("component");
    struct FirstRefusedThenOk(usize);
    impl crate::extensions::backend::caller::HostBridge for FirstRefusedThenOk {
        fn call(&mut self, _: &str, _: &str) -> Result<String, String> {
            self.0 += 1;
            if self.0 == 1 {
                Err(refusal_json(1004))
            } else {
                Ok("{\"done\":true}".to_owned())
            }
        }
    }
    let outcome = run(
        &prepared,
        Box::new(FirstRefusedThenOk(0)),
        &RunBounds::DEFAULT,
        &Arc::new(InvocationClock::new(
            Instant::now() + Duration::from_secs(30),
        )),
        &Arc::new(AtomicBool::new(false)),
        "op",
        &Value::Null,
    );
    assert_eq!(outcome, Ok(json!({"done": true})));
}

#[test]
fn a_host_error_that_is_not_a_permission_error_is_the_components_to_handle() {
    let component = fixtures::calls_host("m", "{}");
    let outcome = run_with_answer(
        &component,
        Err(json!({"code": 2000, "message": "db"}).to_string()),
    );
    // The component returns the host's error text as its `err`, which is a backend failure.
    assert!(
        matches!(outcome, Err(InvocationError::BackendFailure(_))),
        "{outcome:?}"
    );
}

#[test]
fn a_loop_ends_cancelled_within_a_tick_when_its_frame_closes() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let prepared = runtime
        .prepare(&fixtures::forever())
        .expect("a component of the world");
    let bounds = RunBounds {
        fuel: u64::MAX / 2,
        ..RunBounds::DEFAULT
    };
    let open = Arc::new(AtomicBool::new(true));
    let still_open = Arc::clone(&open);
    std::thread::scope(|scope| {
        let looping = scope.spawn(|| {
            run_for_frame(
                &prepared,
                Box::new(Recording {
                    calls: Arc::new(Mutex::new(Vec::new())),
                    answer: Ok("{}".to_owned()),
                }),
                &bounds,
                &Arc::new(InvocationClock::new(
                    Instant::now() + Duration::from_secs(30),
                )),
                &Arc::new(AtomicBool::new(false)),
                Arc::new(move || still_open.load(std::sync::atomic::Ordering::Acquire)),
                "op",
                &json!({}),
            )
        });
        std::thread::sleep(Duration::from_millis(50));
        let closed = Instant::now();
        open.store(false, std::sync::atomic::Ordering::Release);
        let outcome = looping.join().expect("thread");
        assert_eq!(outcome, Err(InvocationError::Cancelled));
        assert!(
            closed.elapsed() < Duration::from_secs(1),
            "ended {:?} after the frame closed",
            closed.elapsed()
        );
    });
}
