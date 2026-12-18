use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{kind, EndLate, HostRunner, Kind, RunMethod, INLINE, SHORT_LOCAL};
use crate::extensions::backend::clock::InvocationClock;
use crate::extensions::backend::error::InvocationError;
use crate::extensions::backend::fixtures;
use crate::extensions::backend::test_support::{setup, Setup};
use crate::extensions::bridge::blocking::user_wait;
use crate::extensions::bridge::dispatch::all_methods;

const INLINE_METHOD: &str = "extension_database_query";
const SHORT_METHOD: &str = "extension_filesystem_write_file";
const LONG_METHOD: &str = "extension_web_fetch";
const USER_METHOD: &str = "extension_dialog_confirm";

struct Rig {
    runner: HostRunner,
    clock: Arc<InvocationClock>,
    cancel: Arc<AtomicBool>,
    ctx: crate::extensions::bridge::dispatch::CallContext,
    _setup: Setup,
}

fn rig(deadline: Duration, user_wait: Duration, run: Arc<RunMethod>) -> Rig {
    rig_ending(deadline, user_wait, run, Arc::new(|_| ()))
}

fn rig_ending(
    deadline: Duration,
    user_wait: Duration,
    run: Arc<RunMethod>,
    end_late: Arc<EndLate>,
) -> Rig {
    let s = setup(&fixtures::echo());
    let clock = Arc::new(InvocationClock::new(Instant::now() + deadline));
    let cancel = Arc::new(AtomicBool::new(false));
    let runner = HostRunner::new(
        &s.ctx,
        Arc::clone(&clock),
        Arc::clone(&cancel),
        user_wait,
        run,
        end_late,
    );
    Rig {
        runner,
        clock,
        cancel,
        ctx: s.ctx.clone(),
        _setup: s,
    }
}

fn class_of(result: Result<Value, crate::extensions::error::BridgeError>) -> String {
    let error = result.expect_err("an error");
    error.details.expect("details")["class"]
        .as_str()
        .expect("a class")
        .to_owned()
}

#[test]
fn the_inline_methods_are_exactly_the_inventory() {
    let mut inline = INLINE.to_vec();
    inline.sort_unstable();
    let mut expected = vec![
        "extension_context_get",
        "extension_database_execute",
        "extension_database_query",
        "extension_database_register_migrations",
        "extension_database_transaction",
        "extension_logging_read",
        "extension_logging_write",
        "extension_permissions_check_database",
        "extension_web_storage_clear",
        "extension_web_storage_get_item",
        "extension_web_storage_keys",
        "extension_web_storage_remove_item",
        "extension_web_storage_set_item",
    ];
    expected.sort_unstable();
    assert_eq!(inline, expected);
}

#[test]
fn every_listed_method_exists_and_no_method_is_in_both_lists() {
    for name in INLINE.iter().chain(SHORT_LOCAL) {
        assert!(
            all_methods().any(|method| method.name == *name),
            "{name} is not a bridge method"
        );
    }
    for name in INLINE {
        assert!(!SHORT_LOCAL.contains(name), "{name} is in both lists");
    }
}

#[test]
fn a_method_in_no_list_is_long_so_it_is_bounded_by_default() {
    assert_eq!(kind("extension_a_method_added_later"), Kind::Long);
    assert_eq!(kind(INLINE_METHOD), Kind::Inline);
    assert_eq!(kind(SHORT_METHOD), Kind::ShortLocal);
    assert_eq!(kind(LONG_METHOD), Kind::Long);
}

#[test]
fn an_inline_method_runs_on_the_calling_thread_and_another_on_a_worker() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let run: Arc<RunMethod> = {
        let seen = Arc::clone(&seen);
        Arc::new(move |_, method, _| {
            seen.lock()
                .expect("lock")
                .push((method.to_owned(), thread::current().id()));
            Ok(json!(null))
        })
    };
    let rig = rig(Duration::from_secs(10), Duration::from_secs(10), run);
    rig.runner.call(INLINE_METHOD, &json!({})).expect("inline");
    rig.runner.call(LONG_METHOD, &json!({})).expect("long");
    let seen = seen.lock().expect("lock");
    let here = thread::current().id();
    assert_eq!(seen[0], (INLINE_METHOD.to_owned(), here));
    assert_ne!(seen[1].1, here, "the long method ran on a worker");
}

#[test]
fn a_stalled_long_method_ends_the_call_with_timeout_while_the_worker_runs_on() {
    let release = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let run: Arc<RunMethod> = {
        let (release, finished) = (Arc::clone(&release), Arc::clone(&finished));
        Arc::new(move |_, _, _| {
            while !release.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(5));
            }
            finished.store(true, Ordering::Release);
            Ok(json!("late"))
        })
    };
    let rig = rig(Duration::from_millis(300), Duration::from_secs(10), run);
    let began = Instant::now();
    let result = rig.runner.call(LONG_METHOD, &json!({}));
    assert!(
        began.elapsed() < Duration::from_millis(1300),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(class_of(result), "timeout");
    assert!(
        !finished.load(Ordering::Acquire),
        "the worker is still running"
    );
    release.store(true, Ordering::Release);
}

#[test]
fn a_cancel_ends_the_wait_at_once() {
    let release = Arc::new(AtomicBool::new(false));
    let run: Arc<RunMethod> = {
        let release = Arc::clone(&release);
        Arc::new(move |_, _, _| {
            while !release.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(5));
            }
            Ok(json!(null))
        })
    };
    let rig = rig(Duration::from_secs(30), Duration::from_secs(30), run);
    let cancel = Arc::clone(&rig.cancel);
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        cancel.store(true, Ordering::Release);
        Instant::now()
    });
    let result = rig.runner.call(LONG_METHOD, &json!({}));
    let ended = Instant::now();
    let cancelled_at = canceller.join().expect("canceller");
    assert!(ended.duration_since(cancelled_at) < Duration::from_millis(100));
    assert_eq!(class_of(result), "cancelled");
    release.store(true, Ordering::Release);
}

#[test]
fn a_cancelled_invocation_takes_no_new_call_of_any_kind() {
    let calls = Arc::new(AtomicUsize::new(0));
    let run: Arc<RunMethod> = {
        let calls = Arc::clone(&calls);
        Arc::new(move |_, _, _| {
            calls.fetch_add(1, Ordering::AcqRel);
            Ok(json!(null))
        })
    };
    let rig = rig(Duration::from_secs(10), Duration::from_secs(10), run);
    rig.cancel.store(true, Ordering::Release);
    for method in [INLINE_METHOD, SHORT_METHOD, LONG_METHOD] {
        assert_eq!(class_of(rig.runner.call(method, &json!({}))), "cancelled");
    }
    assert_eq!(calls.load(Ordering::Acquire), 0);
}

#[test]
fn closing_the_frame_ends_the_wait_with_cancelled() {
    let release = Arc::new(AtomicBool::new(false));
    let run: Arc<RunMethod> = {
        let release = Arc::clone(&release);
        Arc::new(move |_, _, _| {
            while !release.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(5));
            }
            Ok(json!(null))
        })
    };
    let rig = rig(Duration::from_secs(30), Duration::from_secs(30), run);
    let (host, frame) = (Arc::clone(&rig.ctx.host), rig.ctx.session.frame.clone());
    let closer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        host.frames.close(&frame);
    });
    let result = rig.runner.call(LONG_METHOD, &json!({}));
    closer.join().expect("closer");
    assert_eq!(class_of(result), "cancelled");
    release.store(true, Ordering::Release);
}

#[test]
fn the_late_result_of_an_abandoned_call_does_not_reach_the_next_call() {
    let first = Arc::new(AtomicBool::new(true));
    let run: Arc<RunMethod> = {
        let first = Arc::clone(&first);
        Arc::new(move |_, _, _| {
            if first.swap(false, Ordering::AcqRel) {
                thread::sleep(Duration::from_millis(400));
                Ok(json!("late"))
            } else {
                Ok(json!("second"))
            }
        })
    };
    let rig = rig(Duration::from_millis(100), Duration::from_secs(10), run);
    assert_eq!(
        class_of(rig.runner.call(LONG_METHOD, &json!({}))),
        "timeout"
    );
    // The clock has run out for this runner, so a new runner of a new invocation takes the next.
    let next = HostRunner::new(
        &rig.ctx,
        Arc::new(InvocationClock::new(
            Instant::now() + Duration::from_secs(10),
        )),
        Arc::new(AtomicBool::new(false)),
        Duration::from_secs(10),
        Arc::new(|_, _, _| Ok(json!("second"))),
        Arc::new(|_| ()),
    );
    thread::sleep(Duration::from_millis(500));
    assert_eq!(next.call(LONG_METHOD, &json!({})), Ok(json!("second")));
}

#[test]
fn a_wait_for_the_user_does_not_end_at_the_deadline_and_moves_the_clock() {
    let run: Arc<RunMethod> = Arc::new(|_, _, _| {
        user_wait(|| thread::sleep(Duration::from_millis(400)));
        Ok(json!(true))
    });
    let rig = rig(Duration::from_millis(150), Duration::from_secs(10), run);
    let before = rig.clock.deadline();
    assert_eq!(rig.runner.call(USER_METHOD, &json!({})), Ok(json!(true)));
    let moved = rig.clock.deadline().duration_since(before);
    assert!(moved >= Duration::from_millis(400), "moved by {moved:?}");
}

#[test]
fn waits_shorter_than_a_poll_are_all_recorded() {
    // Thirty waits of 5 ms, each begun and ended between two polls of 10 ms, with 1 ms of work
    // between them: about 180 ms in all against a deadline of 100 ms.
    let run: Arc<RunMethod> = Arc::new(|_, _, _| {
        for _ in 0..30 {
            user_wait(|| thread::sleep(Duration::from_millis(5)));
            thread::sleep(Duration::from_millis(1));
        }
        Ok(json!(true))
    });
    let rig = rig(Duration::from_millis(100), Duration::from_secs(10), run);
    assert_eq!(rig.runner.call(USER_METHOD, &json!({})), Ok(json!(true)));
}

#[test]
fn a_wait_past_the_user_wait_bound_ends_with_timeout() {
    let release = Arc::new(AtomicBool::new(false));
    let run: Arc<RunMethod> = {
        let release = Arc::clone(&release);
        Arc::new(move |_, _, _| {
            user_wait(|| {
                while !release.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(5));
                }
            });
            Ok(json!(null))
        })
    };
    let rig = rig(Duration::from_secs(30), Duration::from_millis(150), run);
    let began = Instant::now();
    assert_eq!(
        class_of(rig.runner.call(USER_METHOD, &json!({}))),
        "timeout"
    );
    assert!(began.elapsed() < Duration::from_millis(600));
    release.store(true, Ordering::Release);
}

#[test]
fn a_cancel_during_a_wait_for_the_user_ends_it_at_once() {
    let release = Arc::new(AtomicBool::new(false));
    let run: Arc<RunMethod> = {
        let release = Arc::clone(&release);
        Arc::new(move |_, _, _| {
            user_wait(|| {
                while !release.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(5));
                }
            });
            Ok(json!(null))
        })
    };
    let rig = rig(Duration::from_secs(30), Duration::from_secs(30), run);
    let cancel = Arc::clone(&rig.cancel);
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        cancel.store(true, Ordering::Release);
    });
    let began = Instant::now();
    assert_eq!(
        class_of(rig.runner.call(USER_METHOD, &json!({}))),
        "cancelled"
    );
    assert!(began.elapsed() < Duration::from_millis(400));
    canceller.join().expect("canceller");
    release.store(true, Ordering::Release);
}

#[test]
fn a_short_local_call_running_at_a_cancel_is_awaited_and_its_write_lands() {
    let landed = Arc::new(AtomicBool::new(false));
    let run: Arc<RunMethod> = {
        let landed = Arc::clone(&landed);
        Arc::new(move |_, _, _| {
            thread::sleep(Duration::from_millis(250));
            landed.store(true, Ordering::Release);
            Ok(json!("written"))
        })
    };
    let rig = rig(Duration::from_secs(30), Duration::from_secs(30), run);
    let cancel = Arc::clone(&rig.cancel);
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        cancel.store(true, Ordering::Release);
    });
    let result = rig.runner.call(SHORT_METHOD, &json!({}));
    canceller.join().expect("canceller");
    assert!(landed.load(Ordering::Acquire), "the write landed first");
    assert_eq!(result, Ok(json!("written")));
    assert_eq!(
        class_of(rig.runner.call(SHORT_METHOD, &json!({}))),
        "cancelled",
        "the next call is refused"
    );
}

#[test]
fn a_long_call_abandoned_at_a_cancel_is_ended_again_when_it_finishes_late() {
    let ended = Arc::new(AtomicUsize::new(0));
    let run: Arc<RunMethod> = Arc::new(|_, _, _| {
        thread::sleep(Duration::from_millis(300));
        Ok(json!(null))
    });
    let end_late: Arc<EndLate> = {
        let ended = Arc::clone(&ended);
        Arc::new(move |_| {
            ended.fetch_add(1, Ordering::AcqRel);
        })
    };
    let rig = rig_ending(
        Duration::from_secs(30),
        Duration::from_secs(30),
        run,
        end_late,
    );
    let cancel = Arc::clone(&rig.cancel);
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        cancel.store(true, Ordering::Release);
    });
    assert_eq!(
        class_of(rig.runner.call(LONG_METHOD, &json!({}))),
        "cancelled"
    );
    canceller.join().expect("canceller");
    assert_eq!(
        ended.load(Ordering::Acquire),
        0,
        "the worker has not finished yet"
    );
    let until = Instant::now() + Duration::from_secs(3);
    while ended.load(Ordering::Acquire) == 0 && Instant::now() < until {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        ended.load(Ordering::Acquire),
        1,
        "ended once, after the late finish"
    );
}

#[test]
fn a_call_that_ends_in_time_is_not_ended_again() {
    let ended = Arc::new(AtomicUsize::new(0));
    let end_late: Arc<EndLate> = {
        let ended = Arc::clone(&ended);
        Arc::new(move |_| {
            ended.fetch_add(1, Ordering::AcqRel);
        })
    };
    let rig = rig_ending(
        Duration::from_secs(10),
        Duration::from_secs(10),
        Arc::new(|_, _, _| Ok(json!(null))),
        end_late,
    );
    rig.runner.call(LONG_METHOD, &json!({})).expect("a result");
    thread::sleep(Duration::from_millis(100));
    assert_eq!(ended.load(Ordering::Acquire), 0);
}

#[test]
fn a_worker_releases_its_context_before_it_reports() {
    let rig = rig(
        Duration::from_secs(10),
        Duration::from_secs(10),
        Arc::new(|_, _, _| Ok(json!(null))),
    );
    let before = Arc::strong_count(&rig.ctx.host);
    rig.runner.call(LONG_METHOD, &json!({})).expect("a result");
    assert_eq!(
        Arc::strong_count(&rig.ctx.host),
        before,
        "no clone of the context outlives the call"
    );
}

#[test]
fn the_class_names_are_the_ones_of_the_contract() {
    assert_eq!(InvocationError::Timeout.class(), "timeout");
    assert_eq!(InvocationError::Cancelled.class(), "cancelled");
}
