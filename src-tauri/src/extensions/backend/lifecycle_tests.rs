//! An update, a disable and a removal end the backend calls of the extension and let the next call
//! run the new state (spec 110, FR-019, FR-020, research R8).

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::error::InvocationError;
use super::limits::RunBounds;
use super::test_support::{bundle_at, setup, Setup};
use super::{fixtures, run_call};
use crate::extensions::bridge::dispatch::call;
use crate::extensions::registry::install::install;
use crate::extensions::registry::remove::{remove, set_enabled};

/// Bounds that let a `forever` component run until the gate ends it.
fn long() -> RunBounds {
    RunBounds {
        wall_clock: Duration::from_secs(60),
        fuel: u64::MAX / 2,
        ..RunBounds::DEFAULT
    }
}

fn go() -> Value {
    json!({"operation": "go"})
}

/// Start a call that never ends by itself and wait until it runs.
fn spawn_forever<'a>(
    scope: &'a std::thread::Scope<'a, '_>,
    s: &'a Setup,
) -> std::thread::ScopedJoinHandle<'a, Result<Value, InvocationError>> {
    let handle = scope.spawn(|| run_call(&s.ctx, &go(), &long()));
    let start = Instant::now();
    while s
        .ctx
        .host
        .backends_if_started()
        .is_none_or(|runtime| runtime.scheduler().accepted() == 0)
    {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the call did not start"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    handle
}

#[test]
fn removing_an_extension_ends_its_running_call_with_cancelled() {
    let s = setup(&fixtures::forever());
    std::thread::scope(|scope| {
        let running = spawn_forever(scope, &s);
        s.ctx.host.backend_change(s.extension, || {
            remove(&s.vault, s.extension, false, 10).expect("remove");
        });
        assert_eq!(
            running.join().expect("thread"),
            Err(InvocationError::Cancelled)
        );
    });
    let after = call(&s.ctx, "extension_backend_call", &go());
    assert_eq!(
        after.unwrap_err().code.as_u16(),
        8002,
        "the extension is gone"
    );
}

#[test]
fn disabling_an_extension_ends_its_running_call_too() {
    let s = setup(&fixtures::forever());
    std::thread::scope(|scope| {
        let running = spawn_forever(scope, &s);
        s.ctx.host.backend_change(s.extension, || {
            set_enabled(&s.vault, s.extension, false, 10).expect("disable");
        });
        assert_eq!(
            running.join().expect("thread"),
            Err(InvocationError::Cancelled)
        );
    });
}

#[test]
fn an_update_replaces_the_component_and_the_next_call_runs_the_new_one() {
    let original = fixtures::returns_text("\"one\"");
    let s = setup(&original);
    assert_eq!(
        run_call(&s.ctx, &go(), &RunBounds::DEFAULT),
        Ok(json!("one"))
    );
    assert_eq!(s.ctx.host.backends().compiled_count(), 1);

    let update = bundle_at(&fixtures::returns_text("\"two\""), "2.0.0");
    s.ctx.host.backend_change(s.extension, || {
        install(&s.vault, &update, vec![], false, s.ctx.device, 20).expect("update");
    });
    // A frame of the new version, as the window opens one after an update.
    let fresh = s.ctx_of(s.extension);
    assert_eq!(
        run_call(&fresh, &go(), &RunBounds::DEFAULT),
        Ok(json!("two"))
    );
    assert_eq!(s.ctx.host.backends().compiled_count(), 2);
    s.ctx
        .host
        .backends()
        .prepare_for(s.extension, &original)
        .expect("the old component can compile again");
    assert_eq!(
        s.ctx.host.backends().compiled_count(),
        3,
        "the old component was evicted"
    );
}

#[test]
fn a_call_that_arrives_while_the_change_is_applied_is_cancelled_after_it_ends() {
    let s = setup(&fixtures::returns_text("\"one\""));
    let update = bundle_at(&fixtures::returns_text("\"two\""), "2.0.0");
    let applying = std::sync::atomic::AtomicBool::new(false);
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        let late = scope.spawn(|| {
            while !applying.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let outcome = run_call(&s.ctx, &go(), &RunBounds::DEFAULT);
            (outcome, done.load(std::sync::atomic::Ordering::Acquire))
        });
        s.ctx.host.backend_change(s.extension, || {
            applying.store(true, std::sync::atomic::Ordering::Release);
            let start = Instant::now();
            while s.ctx.host.backend_gate.waiting(s.extension) == 0 {
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "the call did not reach the backend gate"
                );
                std::thread::sleep(Duration::from_millis(2));
            }
            install(&s.vault, &update, vec![], false, s.ctx.device, 20).expect("update");
            done.store(true, std::sync::atomic::Ordering::Release);
        });
        let (outcome, change_was_done) = late.join().expect("thread");
        assert!(
            change_was_done,
            "the call came back only after the change was applied"
        );
        assert_eq!(outcome, Err(super::error::InvocationError::Cancelled));
    });
}

#[test]
fn a_change_of_an_extension_that_never_ran_a_backend_starts_no_runtime() {
    let s = setup(&fixtures::echo());
    s.ctx.host.backend_change(s.extension, || ());
    assert!(!s.ctx.host.backends_started());
}
