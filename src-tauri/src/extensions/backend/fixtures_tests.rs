use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use wasmtime::Store;

use super::*;
use crate::extensions::backend::caller::Caller;
use crate::extensions::backend::clock::InvocationClock;
use crate::extensions::backend::limits::{QueueBounds, RunBounds};
use crate::extensions::backend::runtime::BackendRuntime;

/// Run `handle` of a fixture once with generous bounds and return what the guest answered.
fn run(
    bytes: &[u8],
    invocation: &str,
    answer: Result<String, String>,
) -> (Result<String, String>, Vec<(String, String)>) {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let prepared = runtime
        .prepare(bytes)
        .expect("the fixture is a component of the world");
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut store = Store::new(
        runtime.engine(),
        Caller::new(
            &RunBounds::DEFAULT,
            Arc::new(InvocationClock::new(
                Instant::now() + Duration::from_secs(60),
            )),
            Box::new(Recording {
                calls: calls.clone(),
                answer,
            }),
        ),
    );
    store.limiter(|caller| &mut caller.limiter);
    store.set_fuel(1_000_000_000).expect("fuel is on");
    store.set_epoch_deadline(1_000);
    let instance = prepared.pre.instantiate(&mut store).expect("instantiates");
    let handle = instance
        .get_typed_func::<(String,), (Result<String, String>,)>(&mut store, "handle")
        .expect("handle has the type of the world");
    let (result,) = handle
        .call(&mut store, (invocation.to_owned(),))
        .expect("the guest returns");
    let calls = calls.lock().expect("lock").clone();
    (result, calls)
}

#[test]
fn echo_returns_the_invocation_text() {
    let (result, _) = run(
        &echo(),
        r#"{"kind":"call","name":"x","payload":1}"#,
        Ok(String::new()),
    );
    assert_eq!(
        result,
        Ok(r#"{"kind":"call","name":"x","payload":1}"#.to_owned())
    );
}

#[test]
fn counter_gives_one_each_time_because_every_call_is_a_fresh_instance() {
    for _ in 0..2 {
        let (result, _) = run(&counter(), "{}", Ok(String::new()));
        assert_eq!(result, Ok("1".to_owned()));
    }
}

#[test]
fn returns_text_and_returns_err_answer_with_their_tag() {
    assert_eq!(
        run(&returns_text("not json"), "{}", Ok(String::new())).0,
        Ok("not json".to_owned())
    );
    assert_eq!(
        run(&returns_err("no way"), "{}", Ok(String::new())).0,
        Err("no way".to_owned())
    );
}

#[test]
fn calls_host_passes_its_strings_and_returns_the_hosts_answer() {
    let (result, calls) = run(
        &calls_host("extension_get_info", r#"{"a":1}"#),
        "{}",
        Ok(r#"{"name":"x"}"#.to_owned()),
    );
    assert_eq!(result, Ok(r#"{"name":"x"}"#.to_owned()));
    assert_eq!(
        calls,
        vec![("extension_get_info".to_owned(), r#"{"a":1}"#.to_owned())]
    );

    let (result, _) = run(
        &calls_host("m", "{}"),
        "{}",
        Err(r#"{"code":1004}"#.to_owned()),
    );
    assert_eq!(result, Err(r#"{"code":1004}"#.to_owned()));
}

#[test]
fn calls_host_twice_calls_in_order_and_returns_the_second_answer() {
    let (result, calls) = run(
        &calls_host_twice(("first", "{}"), ("second", "{}")),
        "{}",
        Ok("{}".to_owned()),
    );
    assert_eq!(result, Ok("{}".to_owned()));
    let methods: Vec<&str> = calls.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(methods, ["first", "second"]);
}

#[test]
fn the_fixtures_that_never_answer_are_still_components_of_the_world() {
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    for bytes in [forever(), grow(), traps(), calls_host_in_loop("m", "{}")] {
        runtime.prepare(&bytes).expect("a component of the world");
    }
}
