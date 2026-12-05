use serde_json::json;

use super::*;

fn class_and_code(error: InvocationError) -> (String, u16) {
    let bridge = error.into_bridge();
    let class = bridge
        .details
        .as_ref()
        .and_then(|d| d.get("class"))
        .and_then(|c| c.as_str())
        .unwrap_or_default()
        .to_owned();
    (class, bridge.code.as_u16())
}

#[test]
fn every_class_maps_to_the_code_and_name_of_research_r9() {
    let table = [
        (InvocationError::NoBackend, "no_backend", 8001),
        (InvocationError::Timeout, "timeout", 7000),
        (InvocationError::OutOfCpu, "out_of_cpu", 7000),
        (InvocationError::OutOfMemory, "out_of_memory", 7000),
        (InvocationError::ResultTooLarge, "result_too_large", 7000),
        (InvocationError::Busy, "busy", 7000),
        (
            InvocationError::InvalidPayload("x".into()),
            "invalid_payload",
            3001,
        ),
        (InvocationError::InvalidResult, "invalid_result", 3001),
        (
            InvocationError::BackendFailure("x".into()),
            "backend_failure",
            3100,
        ),
        (InvocationError::Unverified, "backend_failure", 3100),
        (InvocationError::Cancelled, "cancelled", 3101),
    ];
    for (error, class, code) in table {
        let label = format!("{error:?}");
        assert_eq!(class_and_code(error), (class.to_owned(), code), "{label}");
    }
}

#[test]
fn the_details_of_a_class_hold_the_class_and_nothing_else() {
    for error in [
        InvocationError::NoBackend,
        InvocationError::Timeout,
        InvocationError::Busy,
        InvocationError::Cancelled,
        InvocationError::Unverified,
    ] {
        let class = error.class();
        assert_eq!(
            error.into_bridge().details,
            Some(json!({ "class": class })),
            "{class}"
        );
    }
}

#[test]
fn a_denial_keeps_the_code_and_details_of_the_host_call_and_gains_the_class() {
    let denied = BridgeError::new(ExtensionErrorCode::PermissionDenied, "denied")
        .with_details(json!({ "target": "notes" }));
    let bridge = InvocationError::Permission(denied).into_bridge();
    assert_eq!(bridge.code, ExtensionErrorCode::PermissionDenied);
    assert_eq!(bridge.message, "denied");
    assert_eq!(
        bridge.details,
        Some(json!({ "target": "notes", "class": "permission_denied" }))
    );
}

#[test]
fn a_prompt_passes_through_exactly_as_the_host_call_gave_it() {
    let prompt = BridgeError::new(ExtensionErrorCode::PermissionPromptRequired, "ask")
        .with_details(json!({ "target": "notes", "operation": "read" }));
    let bridge = InvocationError::Permission(prompt.clone()).into_bridge();
    assert_eq!(bridge.code, prompt.code);
    assert_eq!(bridge.message, prompt.message);
    assert_eq!(bridge.details, prompt.details);
    assert_eq!(
        bridge.asks,
        Some(Box::new(crate::extensions::error::Asks::Nothing))
    );
}

#[test]
fn the_message_of_a_failure_is_the_components_own() {
    let bridge = InvocationError::BackendFailure("bad input".into()).into_bridge();
    assert_eq!(bridge.message, "bad input");
}

#[test]
fn the_fixed_messages_name_no_table_file_or_extension() {
    for error in [
        InvocationError::NoBackend,
        InvocationError::Timeout,
        InvocationError::OutOfCpu,
        InvocationError::OutOfMemory,
        InvocationError::ResultTooLarge,
        InvocationError::Busy,
        InvocationError::InvalidResult,
        InvocationError::Cancelled,
        InvocationError::Unverified,
    ] {
        let message = error.clone().into_bridge().message;
        for word in ["table", "file ", "path", ".wasm", "haex_"] {
            assert!(!message.contains(word), "{error:?}: {message}");
        }
    }
}
