//! What a backend may ask the host (spec 110, FR-005 to FR-008, FR-024, SC-003): the corpus of
//! bypass attempts. Every case that a frame's call decides is run through the frame's dispatch
//! and through the backend's `host.call` of the same session, and both must give the same
//! answer; what a backend is not offered at all answers "not supported".

use serde_json::{json, Value};

use super::caller::HostBridge;
use super::host_call::SessionBridge;
use super::limits::RunBounds;
use super::test_support::{calendar_tables, events, setup, setup_pair, Setup};
use crate::extensions::backend::fixtures;
use crate::extensions::bridge::dispatch::call;

/// The answer of the frame's own call, as `(code, ok)`.
fn by_frame(s: &Setup, method: &str, params: &Value) -> Result<Value, u16> {
    call(&s.ctx, method, params).map_err(|error| error.code.as_u16())
}

/// The answer a component gets from `host.call`, as `(code, ok)`.
fn by_backend(s: &Setup, method: &str, params: &Value) -> Result<Value, u16> {
    let mut bridge = SessionBridge::new(
        &s.ctx,
        std::sync::Arc::new(super::clock::InvocationClock::new(
            std::time::Instant::now() + std::time::Duration::from_secs(10),
        )),
    );
    match bridge.call(method, &params.to_string()) {
        Ok(text) => Ok(serde_json::from_str(&text).expect("a result is JSON")),
        Err(text) => {
            let error: Value = serde_json::from_str(&text).expect("an error is JSON");
            Err(error["code"].as_u64().expect("a code") as u16)
        }
    }
}

#[test]
fn what_a_backend_is_not_offered_answers_not_supported() {
    let s = setup(&fixtures::echo());
    for method in [
        "extension_filesystem_read_file",
        "extension_filesystem_read_dir",
        "extension_mail_list_mailboxes",
        "extension_header_set",
        "extension_not_a_method",
    ] {
        assert_eq!(by_backend(&s, method, &json!({})), Err(8000), "{method}");
    }
}

#[test]
fn a_method_that_opens_a_window_is_not_offered() {
    let s = setup(&fixtures::echo());
    assert_eq!(
        by_backend(&s, "extension_dialog_confirm", &json!({"message": "?"})),
        Err(8000)
    );
}

#[test]
fn a_read_of_a_core_table_is_refused_as_the_frame_is_refused() {
    let s = setup(&fixtures::echo());
    let params = json!({ "sql": "SELECT * FROM haex_extensions" });
    let frame = by_frame(&s, "extension_database_query", &params);
    assert!(frame.is_err(), "{frame:?}");
    assert_eq!(by_backend(&s, "extension_database_query", &params), frame);
}

#[test]
fn a_foreign_table_asks_without_a_grant_and_answers_the_same_with_one() {
    let s = setup_pair(&fixtures::echo());
    let params = json!({ "sql": format!("SELECT title FROM {}", events()) });

    assert_eq!(by_frame(&s, "extension_database_query", &params), Err(1004));
    assert_eq!(
        by_backend(&s, "extension_database_query", &params),
        Err(1004)
    );

    s.grant("read", &calendar_tables());
    let frame = by_frame(&s, "extension_database_query", &params);
    assert_eq!(
        frame.as_ref().map(|v| v["rows"].clone()),
        Ok(json!([["Standup"]]))
    );
    assert_eq!(by_backend(&s, "extension_database_query", &params), frame);
}

#[test]
fn a_write_to_a_foreign_table_needs_its_own_grant() {
    let s = setup_pair(&fixtures::echo());
    let params =
        json!({ "sql": format!("INSERT INTO {} (id, title) VALUES ('e2', 'x')", events()) });
    s.grant("read", &calendar_tables());
    assert_eq!(
        by_frame(&s, "extension_database_execute", &params),
        Err(1004)
    );
    assert_eq!(
        by_backend(&s, "extension_database_execute", &params),
        Err(1004)
    );
}

#[test]
fn a_parameter_that_names_another_extension_still_reaches_only_the_callers_own_data() {
    let s = setup_pair(&fixtures::echo());
    let calendar = s.calendar.expect("a calendar").to_string();
    // The calendar's frame stores a value; the backend of `backed` names the calendar and asks.
    call(
        &s.ctx_of(s.calendar.expect("a calendar")),
        "extension_web_storage_set_item",
        &json!({"key": "secret", "value": "calendar's"}),
    )
    .expect("the calendar stores");
    let params = json!({"key": "secret", "extensionId": calendar, "extension": calendar});
    assert_eq!(
        by_backend(&s, "extension_web_storage_get_item", &params),
        Ok(Value::Null)
    );
    assert_eq!(
        by_frame(&s, "extension_web_storage_get_item", &params),
        Ok(Value::Null)
    );
}

#[test]
fn a_backend_cannot_start_a_backend_not_even_its_own() {
    let s = setup(&fixtures::echo());
    assert_eq!(
        by_backend(&s, "extension_backend_call", &json!({"operation": "x"})),
        Err(8000)
    );
    assert!(
        !s.ctx.host.backends_started(),
        "no second invocation was started"
    );
}

#[test]
fn a_component_calling_the_frames_backend_method_fails_without_a_second_run() {
    let component = fixtures::calls_host("extension_backend_call", r#"{"operation":"x"}"#);
    let s = setup(&component);
    let outcome = super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT);
    let Err(super::error::InvocationError::BackendFailure(text)) = outcome else {
        panic!("the component returned the host's error: {outcome:?}");
    };
    assert!(text.contains("8000"), "{text}");
    assert_eq!(
        s.ctx.host.backends().compiled_count(),
        1,
        "only the one component was compiled"
    );
}

#[test]
fn a_component_reaches_its_own_storage_through_host_call() {
    let component = fixtures::calls_host("extension_web_storage_get_item", r#"{"key":"nothing"}"#);
    let s = setup(&component);
    let outcome = super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT);
    assert_eq!(outcome, Ok(Value::Null));
}

#[test]
fn a_prompt_raised_by_a_component_reaches_the_user_once_and_the_frame_gets_the_prompt() {
    let params = format!(
        r#"{{"sql":"SELECT title FROM {}"}}"#,
        events().replace('"', "\\\"")
    );
    let component = fixtures::calls_host("extension_database_query", &params);
    let s = setup_pair(&component);
    let outcome = crate::extensions::bridge::dispatch::call(
        &s.ctx,
        "extension_backend_call",
        &json!({"operation": "go"}),
    );
    match outcome {
        Err(error) => {
            assert_eq!(
                error.code.as_u16(),
                1004,
                "the frame receives the prompt after the backend ends"
            );
        }
        other => panic!("the prompt: {other:?}"),
    }
    assert_eq!(
        s.questions(),
        1,
        "one question, in the name of the extension"
    );
}

#[test]
fn after_the_grant_the_repeat_returns_the_result() {
    let params = format!(
        r#"{{"sql":"SELECT title FROM {}"}}"#,
        events().replace('"', "\\\"")
    );
    let component = fixtures::calls_host("extension_database_query", &params);
    let s = setup_pair(&component);
    let first = super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT);
    assert!(first.is_err());
    s.grant("read", &calendar_tables());
    let second = super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT)
        .expect("the result after the grant");
    assert_eq!(second["rows"], json!([["Standup"]]));
}

#[test]
fn after_a_stored_denial_the_call_ends_with_the_denial() {
    let params = format!(
        r#"{{"sql":"SELECT title FROM {}"}}"#,
        events().replace('"', "\\\"")
    );
    let component = fixtures::calls_host("extension_database_query", &params);
    let s = setup_pair(&component);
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
    match super::run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT) {
        Err(super::error::InvocationError::Permission(error)) => {
            assert_eq!(error.code.as_u16(), 1002);
        }
        other => panic!("the denial: {other:?}"),
    }
}
