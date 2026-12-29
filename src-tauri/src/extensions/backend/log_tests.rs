//! What goes into the extension's log (spec 110, FR-021): the class of what went wrong and no
//! internals, written through the same function the extension's own `extension_logging_write`
//! uses, and readable with `extension_logging_read`.

use std::time::Duration;

use serde_json::{json, Value};

use super::limits::RunBounds;
use super::test_support::{calendar_tables, events, setup, setup_pair, Setup};
use super::{call_with, fixtures};
use crate::extensions::bridge::dispatch::call;

/// The classes in the extension's log, newest first.
fn classes(s: &Setup) -> Vec<String> {
    let entries = call(&s.ctx, "extension_logging_read", &json!({})).expect("the log reads");
    entries
        .as_array()
        .expect("an array")
        .iter()
        .filter_map(|entry| entry["metadata"].as_str())
        .filter_map(|metadata| serde_json::from_str::<Value>(metadata).ok())
        .filter_map(|metadata| metadata["class"].as_str().map(str::to_owned))
        .collect()
}

fn short() -> RunBounds {
    RunBounds {
        wall_clock: Duration::from_millis(200),
        ..RunBounds::DEFAULT
    }
}

fn go() -> Value {
    json!({"operation": "go"})
}

#[test]
fn a_method_the_backend_is_not_offered_is_logged_with_its_class() {
    // The one method a backend is never offered: starting a backend.
    let s = setup(&fixtures::calls_host("extension_backend_call", "{}"));
    let _ = call_with(&s.ctx, &go(), &RunBounds::DEFAULT);
    let classes = classes(&s);
    assert_eq!(
        classes.iter().filter(|c| *c == "not_supported").count(),
        1,
        "{classes:?}"
    );
}

#[test]
fn a_denial_is_logged_once_where_it_was_refused() {
    let params = format!(
        r#"{{"sql":"SELECT title FROM {}"}}"#,
        events().replace('"', "\\\"")
    );
    let s = setup_pair(&fixtures::calls_host("extension_database_query", &params));
    crate::extensions::commands::permissions::set(
        &s.vault,
        s.ctx.device,
        crate::extensions::commands::permissions::PermissionSetArgs {
            extension_id: s.extension.to_string(),
            kind: "database".into(),
            action: "read".into(),
            target: calendar_tables(),
            status: "denied".into(),
            replaces: None,
        },
        4,
    )
    .expect("deny");
    let _ = call_with(&s.ctx, &go(), &RunBounds::DEFAULT);
    let classes = classes(&s);
    assert_eq!(
        classes.iter().filter(|c| *c == "permission_denied").count(),
        1,
        "{classes:?}"
    );
}

#[test]
fn a_prompt_is_not_logged() {
    let params = format!(
        r#"{{"sql":"SELECT title FROM {}"}}"#,
        events().replace('"', "\\\"")
    );
    let s = setup_pair(&fixtures::calls_host("extension_database_query", &params));
    let _ = call_with(&s.ctx, &go(), &RunBounds::DEFAULT);
    assert!(classes(&s).is_empty());
}

#[test]
fn a_timeout_is_logged() {
    let s = setup(&fixtures::forever());
    let _ = call_with(&s.ctx, &go(), &short());
    assert_eq!(classes(&s), ["timeout"]);
}

#[test]
fn a_failed_backend_is_logged() {
    let s = setup(&fixtures::returns_err("no way"));
    let _ = call_with(&s.ctx, &go(), &RunBounds::DEFAULT);
    assert_eq!(classes(&s), ["backend_failure"]);
}

#[test]
fn a_call_with_nothing_to_run_or_a_wrong_parameter_is_not_logged() {
    let s = setup(&fixtures::echo());
    let _ = call_with(&s.ctx, &json!({}), &RunBounds::DEFAULT);
    assert!(classes(&s).is_empty());
}

#[test]
fn a_busy_call_and_the_other_classes_that_end_a_call_are_logged() {
    use super::error::InvocationError;

    // Which ends of a call are written to the log, and which are not.
    for error in [
        InvocationError::Busy,
        InvocationError::Timeout,
        InvocationError::OutOfCpu,
        InvocationError::OutOfMemory,
        InvocationError::BackendFailure("x".to_owned()),
        InvocationError::Unverified,
        InvocationError::InvalidResult,
        InvocationError::ResultTooLarge,
        InvocationError::Cancelled,
    ] {
        assert!(super::loggable(&error), "{error:?}");
    }
    for error in [
        InvocationError::NoBackend,
        InvocationError::InvalidPayload("x".to_owned()),
    ] {
        assert!(!super::loggable(&error), "{error:?}");
    }

    // And what is written is the class, through the extension's own log.
    let s = setup(&fixtures::echo());
    super::log_failure(
        &s.ctx,
        InvocationError::Busy.class(),
        "the backend is busy, try again",
        None,
    );
    assert_eq!(classes(&s), ["busy"]);
}

/// The metadata of the newest entry in the extension's log.
fn newest(s: &Setup) -> Value {
    let entries = call(&s.ctx, "extension_logging_read", &json!({})).expect("the log reads");
    let metadata = entries[0]["metadata"].as_str().expect("metadata");
    serde_json::from_str(metadata).expect("json")
}

#[test]
fn a_reached_bound_is_logged_with_its_name_and_value() {
    let slow = setup(&fixtures::forever());
    let bounds = RunBounds {
        fuel: u64::MAX / 2,
        ..short()
    };
    let _ = call_with(&slow.ctx, &go(), &bounds);
    assert_eq!(
        newest(&slow),
        json!({"class": "timeout", "limit": "wallClockMs", "value": 200})
    );

    let large = setup(&fixtures::grow());
    let bounds = RunBounds {
        memory_bytes: 2 * 1024 * 1024,
        ..RunBounds::DEFAULT
    };
    let _ = call_with(&large.ctx, &go(), &bounds);
    assert_eq!(
        newest(&large),
        json!({"class": "out_of_memory", "limit": "memoryMib", "value": 2})
    );
}

#[test]
fn a_call_that_waited_out_its_run_time_in_the_queue_names_that_bound() {
    let s = setup(&fixtures::echo());
    let runtime = s.ctx.host.backends();
    let never = std::sync::atomic::AtomicBool::new(false);
    let later = std::time::Instant::now() + Duration::from_secs(30);
    let _held: Vec<_> = (0..runtime.queue_bounds().running_per_extension)
        .map(|_| {
            runtime
                .scheduler()
                .acquire(s.ctx.session.extension_id, later, &never)
                .expect("a free place")
        })
        .collect();
    let _ = call_with(&s.ctx, &go(), &short());
    assert_eq!(
        newest(&s),
        json!({"class": "busy", "limit": "wallClockMs", "value": 200})
    );
}
