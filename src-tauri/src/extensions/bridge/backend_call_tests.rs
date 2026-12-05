//! `extension_backend_call` from a frame (spec 110, contract `bridge-backend.md` §1).

// The test switches an extension off directly in the registry.
#![allow(clippy::disallowed_methods)]

use serde_json::{json, Value};

use super::allowlist::METHODS;
use super::dispatch::call;
use crate::extensions::backend;
use crate::extensions::backend::fixtures;
use crate::extensions::backend::test_support::{setup, setup_without_backend};
use crate::extensions::error::BridgeError;

const METHOD: &str = "extension_backend_call";

fn code_and_class(outcome: Result<Value, BridgeError>) -> (u16, Option<String>) {
    let error = outcome.expect_err("an error");
    let class = error
        .details
        .as_ref()
        .and_then(|d| d.get("class"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    (error.code.as_u16(), class)
}

#[test]
fn the_method_is_on_the_allowlist_with_its_module() {
    let method = METHODS
        .iter()
        .find(|method| method.name == METHOD)
        .expect("on the allowlist");
    assert_eq!(method.module, backend::MODULE);
}

#[test]
fn a_frame_gets_the_result_of_its_backend() {
    let s = setup(&fixtures::echo());
    let result = call(
        &s.ctx,
        METHOD,
        &json!({"operation": "parse", "payload": {"a": 1}}),
    )
    .unwrap();
    assert_eq!(
        result,
        json!({"kind": "call", "name": "parse", "payload": {"a": 1}})
    );
}

#[test]
fn a_call_without_a_payload_passes_null() {
    let s = setup(&fixtures::echo());
    let result = call(&s.ctx, METHOD, &json!({"operation": "x"})).unwrap();
    assert_eq!(result["payload"], Value::Null);
}

#[test]
fn an_extension_without_a_backend_answers_no_backend() {
    let s = setup_without_backend();
    assert_eq!(
        code_and_class(call(&s.ctx, METHOD, &json!({"operation": "x"}))),
        (8001, Some("no_backend".to_owned()))
    );
}

#[test]
fn a_development_frame_answers_no_backend() {
    let s = setup(&fixtures::echo());
    let mut dev = s.ctx.clone();
    dev.session = s.ctx.host.frames.open_dev(s.extension, "tab-dev");
    // The handler answers it; the dispatch would first ask whether the development version loads.
    assert_eq!(
        code_and_class(backend::call(&dev, &json!({"operation": "x"}))),
        (8001, Some("no_backend".to_owned()))
    );
}

#[test]
fn a_disabled_extension_answers_disabled_before_any_component_is_read() {
    let s = setup(&fixtures::echo());
    s.db.write(|tx| {
        tx.execute("UPDATE extensions SET enabled = 0", &[])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(
        code_and_class(call(&s.ctx, METHOD, &json!({"operation": "x"}))).0,
        8002
    );
    assert!(!s.ctx.host.backends_started());
}

#[test]
fn parameters_of_the_wrong_shape_answer_invalid_payload() {
    let s = setup(&fixtures::echo());
    let long = "a".repeat(129);
    let cases = [
        Value::Null,
        json!([]),
        json!("operation"),
        json!({}),
        json!({"operation": 1}),
        json!({"operation": ""}),
        json!({"operation": long}),
        json!({"payload": 1}),
    ];
    for params in cases {
        assert_eq!(
            code_and_class(call(&s.ctx, METHOD, &params)),
            (3001, Some("invalid_payload".to_owned())),
            "{params}"
        );
    }
    assert!(
        !s.ctx.host.backends_started(),
        "nothing was started for a bad call"
    );
}

#[test]
fn an_operation_of_128_characters_is_accepted() {
    let s = setup(&fixtures::echo());
    let name = "a".repeat(128);
    assert!(call(&s.ctx, METHOD, &json!({"operation": name})).is_ok());
}
