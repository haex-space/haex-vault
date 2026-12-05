//! A real signed bundle, end to end (spec 110, `contracts/manifest-backend.md`): a bundle with a
//! backend block is built with the format's own builder, installed and called through the bridge,
//! and every refusal of the contract's table is seen as the format or the host gives it.

use serde_json::{json, Value};

use super::fixtures;
use super::test_support::{bundle, setup, setup_without_backend, try_backend_bundle, BACKEND};
use crate::extensions::bridge::dispatch::call;
use crate::extensions::registry::install::install_preview;

#[test]
fn a_signed_bundle_with_a_backend_installs_and_is_called_through_the_bridge() {
    let s = setup(&fixtures::echo());
    let first = call(
        &s.ctx,
        "extension_backend_call",
        &json!({"operation": "echo", "payload": [1, 2]}),
    );
    let second = call(
        &s.ctx,
        "extension_backend_call",
        &json!({"operation": "echo", "payload": [1, 2]}),
    );
    let expected = json!({"kind": "call", "name": "echo", "payload": [1, 2]});
    assert_eq!(first.as_ref().ok(), Some(&expected));
    assert_eq!(
        second.as_ref().ok(),
        Some(&expected),
        "the same answer twice: nothing is kept"
    );
}

/// What refuses a bundle with this block: the format at signing (the builder checks the manifest
/// with the verifier's rules, so the `haex` tool refuses it too), or else the preview of the host.
fn refused_kind(block: &str) -> String {
    let bytes = match try_backend_bundle(&fixtures::echo(), block) {
        Ok(bytes) => bytes,
        Err(error) => return error.kind.as_str().to_owned(),
    };
    let s = setup_without_backend();
    let preview = s
        .vault
        .read_blocking(move |q| install_preview(q, &bytes).map_err(Into::into))
        .expect("preview");
    preview
        .error
        .map_or_else(|| "accepted".to_owned(), |error| error.kind)
}

#[test]
fn every_refusal_of_the_contracts_table_is_seen() {
    let cases: [(&str, &str); 14] = [
        (r#""backend.wasm""#, "manifest_invalid"),
        (
            r#"{"component":"backend/backend.wasm","world":"haex:backend@0.1.0","surprise":1}"#,
            "manifest_invalid",
        ),
        (r#"{"world":"haex:backend@0.1.0"}"#, "manifest_invalid"),
        (
            r#"{"component":"backend/backend.wasm"}"#,
            "manifest_invalid",
        ),
        (
            r#"{"component":1,"world":"haex:backend@0.1.0"}"#,
            "manifest_invalid",
        ),
        (
            r#"{"component":"/backend/backend.wasm","world":"haex:backend@0.1.0"}"#,
            "manifest_invalid",
        ),
        (
            r#"{"component":"backend/backend.bin","world":"haex:backend@0.1.0"}"#,
            "manifest_invalid",
        ),
        (
            r#"{"component":"backend/other.wasm","world":"haex:backend@0.1.0"}"#,
            "manifest_invalid",
        ),
        (
            r#"{"component":"backend/backend.wasm","world":"haex:Backend@1"}"#,
            "manifest_invalid",
        ),
        (
            r#"{"component":"backend/backend.wasm","world":"haex:backend@0.1.0","resources":{"memoryMiB":0}}"#,
            "manifest_invalid",
        ),
        (
            r#"{"component":"backend/backend.wasm","world":"haex:backend@0.1.0","resources":{"cpu":1}}"#,
            "manifest_invalid",
        ),
        (
            r#"{"component":"backend/backend.wasm","world":"haex:backend@9.9.9"}"#,
            "backend_world_unsupported",
        ),
        (BACKEND, "accepted"),
        (
            r#"{"component":"backend/backend.wasm","world":"haex:backend@0.1.0","resources":{"wallClockMs":600000,"memoryMiB":4096,"fuel":9007199254740991}}"#,
            "accepted",
        ),
    ];
    for (block, kind) in cases {
        assert_eq!(refused_kind(block), kind, "{block}");
    }
}

#[test]
fn a_component_that_is_not_one_is_refused_by_the_host_not_the_format() {
    let s = setup_without_backend();
    let bytes = bundle(b"not wasm", Some(BACKEND), "{}");
    let preview = s
        .vault
        .read_blocking(move |q| install_preview(q, &bytes).map_err(Into::into))
        .expect("preview");
    assert_eq!(
        preview.error.map(|e| e.kind).as_deref(),
        Some("backend_component_invalid")
    );
}

#[test]
fn the_answer_of_a_call_is_json_the_sdk_can_read() {
    let s = setup(&fixtures::echo());
    let answered = crate::extensions::bridge::dispatch::answer(
        json!(7),
        call(&s.ctx, "extension_backend_call", &json!({"operation": "x"})),
    );
    assert_eq!(answered["id"], json!(7));
    assert!(answered.get("result").is_some_and(Value::is_object));
}
