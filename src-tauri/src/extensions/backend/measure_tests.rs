//! Numbers for the defaults of spec 110 (research R4 and R5), taken with
//! `cargo test --lib extensions::backend::measure -- --ignored --nocapture`. They are not tests of
//! behaviour, so they are ignored; run them on a device or desktop to refresh the table of R5.
//! `HAEX_BACKEND_MEASURE_WASM` names a real component to time; without it the echo fixture is timed.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use wasmtime::Store;

use super::caller::Caller;
use super::clock::InvocationClock;
use super::fixtures::{self, Recording};
use super::invoke::run;
use super::limits::{QueueBounds, RunBounds};
use super::runtime::BackendRuntime;

fn component() -> (String, Vec<u8>) {
    match std::env::var("HAEX_BACKEND_MEASURE_WASM") {
        Ok(path) => (
            path.clone(),
            std::fs::read(&path).expect("the component is readable"),
        ),
        Err(_) => ("the echo fixture".to_owned(), fixtures::echo()),
    }
}

#[test]
#[ignore = "a measurement, not a behaviour"]
fn compile_and_call_times_of_a_component() {
    let (name, bytes) = component();
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let start = Instant::now();
    let prepared = runtime.prepare(&bytes).expect("a component of the world");
    let compile = start.elapsed();

    let calls = 1000;
    let start = Instant::now();
    for _ in 0..calls {
        let bridge = Recording {
            calls: Arc::new(Mutex::new(Vec::new())),
            answer: Ok("{}".to_owned()),
        };
        let outcome = run(
            &prepared,
            Box::new(bridge),
            &RunBounds::DEFAULT,
            &Arc::new(InvocationClock::new(
                Instant::now() + Duration::from_secs(10),
            )),
            &Arc::new(AtomicBool::new(false)),
            "echo",
            &json!({"a": 1}),
        );
        assert!(outcome.is_ok() || outcome.is_err());
    }
    let per_call = start.elapsed() / calls;
    println!(
        "MEASURE {name}: {} bytes, compile {compile:?}, instantiate and call {per_call:?} ({calls} calls)",
        bytes.len()
    );
}

#[test]
#[ignore = "a measurement, not a behaviour"]
fn how_long_a_tight_loop_takes_to_burn_its_fuel() {
    // Fuel that is still unsynced when a call ends by the epoch is lost, so the rate is taken the
    // other way round: how long a loop runs on a given amount of fuel until the fuel traps it.
    let runtime = BackendRuntime::new(QueueBounds::DEFAULT);
    let prepared = runtime
        .prepare(&fixtures::forever())
        .expect("a component of the world");
    let fuel: u64 = 2_000_000_000;
    let mut store = Store::new(
        &prepared.engine,
        Caller::new(
            &RunBounds::DEFAULT,
            Arc::new(InvocationClock::new(
                Instant::now() + Duration::from_secs(600),
            )),
            Box::new(Recording {
                calls: Arc::new(Mutex::new(Vec::new())),
                answer: Ok(String::new()),
            }),
        ),
    );
    store.set_fuel(fuel).expect("fuel is on");
    store.set_epoch_deadline(u64::MAX / 4);
    let instance = prepared.pre.instantiate(&mut store).expect("instantiates");
    let handle = instance
        .get_typed_func::<(String,), (Result<String, String>,)>(&mut store, "handle")
        .expect("handle");
    let start = Instant::now();
    let outcome = handle.call(&mut store, (String::new(),));
    let elapsed = start.elapsed();
    assert!(outcome.is_err(), "the loop ends by its fuel");
    println!(
        "MEASURE a tight loop burned {fuel} fuel in {elapsed:?}, so about {} fuel per second",
        (fuel as f64 / elapsed.as_secs_f64()) as u64
    );
}

#[test]
#[ignore = "a measurement, not a behaviour"]
fn what_a_repeat_load_of_a_component_costs() {
    use sha2::{Digest, Sha256};

    use super::source::load;
    use super::test_support::{setup, COMPONENT_PATH};
    use crate::extensions::bundle::store::read_verified_file_within;

    let (name, bytes) = component();
    let s = setup(&bytes);
    let bounds = RunBounds::DEFAULT;

    let start = Instant::now();
    load(&s.ctx, &bounds).expect("the first load compiles");
    let first = start.elapsed();

    let loads = 20;
    let start = Instant::now();
    for _ in 0..loads {
        load(&s.ctx, &bounds).expect("a repeat load");
    }
    let repeat = start.elapsed() / loads;

    let bundle_id = s.bundle_id;
    let max = bounds.max_component;
    let start = Instant::now();
    for _ in 0..loads {
        s.ctx
            .db
            .read_blocking(move |q| {
                let read = read_verified_file_within(q, bundle_id, COMPONENT_PATH, max)?;
                assert!(matches!(
                    read,
                    crate::extensions::bundle::store::VerifiedFile::Data(_)
                ));
                Ok(())
            })
            .expect("read and verified");
    }
    let read_and_verify = start.elapsed() / loads;

    let start = Instant::now();
    for _ in 0..loads {
        std::hint::black_box(Sha256::digest(&bytes));
    }
    let one_hash = start.elapsed() / loads;

    println!(
        "MEASURE {name}: {} bytes, first load {first:?}, repeat load {repeat:?}, of which read and verify {read_and_verify:?}, one SHA-256 {one_hash:?}",
        bytes.len()
    );
}
