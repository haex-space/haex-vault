//! How an invocation of a backend can end badly, and how that reaches the frame (spec 110,
//! FR-017, research R9).
//!
//! The classes keep the codes the SDK knows; the class name travels in `details.class`, so a
//! caller tells `timeout` from `busy` without a new code. Every message is generic: it never
//! names a table, a file or another extension. The one text that is not ours is the message a
//! component returns with `err`, which the contract says must be fit for the extension's user.

use serde_json::{json, Value};

use crate::extensions::error::{Asks, BridgeError, ExtensionErrorCode};

/// One variant per class of FR-017.
#[derive(Debug, Clone, PartialEq)]
pub enum InvocationError {
    /// The extension has none, or the frame is a development frame.
    NoBackend,
    /// The wall clock ran out, queue time included.
    Timeout,
    /// The fuel ran out.
    OutOfCpu,
    /// The memory limit refused growth.
    OutOfMemory,
    /// A host call of the invocation was refused or raised the prompt, and the invocation ended
    /// in an error: the error of that host call, unchanged (research R7).
    Permission(BridgeError),
    /// The component returned `err`, or trapped; the message is the component's, or "the backend
    /// stopped" for a trap.
    BackendFailure(String),
    /// The parameters of the call do not have the shape of the contract, or the payload is too
    /// large. The text says what is wrong with the caller's own input.
    InvalidPayload(String),
    /// The component's result is not valid JSON.
    InvalidResult,
    /// The component's result is over the bound.
    ResultTooLarge,
    /// The queue is full, or the call was not served in time.
    Busy,
    /// The extension was updated, disabled or removed while the call ran or waited.
    Cancelled,
    /// The stored component failed its hash check (SC-007): it is not run.
    Unverified,
}

impl InvocationError {
    /// The stable name in `details.class`.
    pub fn class(&self) -> &'static str {
        match self {
            Self::NoBackend => "no_backend",
            Self::Timeout => "timeout",
            Self::OutOfCpu => "out_of_cpu",
            Self::OutOfMemory => "out_of_memory",
            Self::Permission(error) if error.code == ExtensionErrorCode::PermissionDenied => {
                "permission_denied"
            }
            Self::Permission(_) => "prompt_required",
            Self::BackendFailure(_) | Self::Unverified => "backend_failure",
            Self::InvalidPayload(_) => "invalid_payload",
            Self::InvalidResult => "invalid_result",
            Self::ResultTooLarge => "result_too_large",
            Self::Busy => "busy",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn into_bridge(self) -> BridgeError {
        let class = self.class();
        let (code, message) = match self {
            Self::NoBackend => (
                ExtensionErrorCode::NotAvailable,
                "this extension has no backend",
            ),
            Self::Timeout => (
                ExtensionErrorCode::LimitExceeded,
                "the backend took too long",
            ),
            Self::OutOfCpu => (
                ExtensionErrorCode::LimitExceeded,
                "the backend used too much computation",
            ),
            Self::OutOfMemory => (
                ExtensionErrorCode::LimitExceeded,
                "the backend used too much memory",
            ),
            Self::ResultTooLarge => (
                ExtensionErrorCode::LimitExceeded,
                "the result of the backend is too large",
            ),
            Self::Busy => (
                ExtensionErrorCode::LimitExceeded,
                "the backend is busy, try again",
            ),
            Self::InvalidResult => (
                ExtensionErrorCode::Validation,
                "the result of the backend is not valid JSON",
            ),
            Self::InvalidPayload(message) => {
                return BridgeError::new(ExtensionErrorCode::Validation, message)
                    .with_details(json!({ "class": class }));
            }
            Self::BackendFailure(message) => {
                return BridgeError::new(ExtensionErrorCode::BackendFailed, message)
                    .with_details(json!({ "class": class }));
            }
            Self::Unverified => (
                ExtensionErrorCode::BackendFailed,
                "the backend failed its check",
            ),
            Self::Cancelled => (
                ExtensionErrorCode::Cancelled,
                "the backend was stopped before it answered",
            ),
            Self::Permission(mut error) => {
                if error.code == ExtensionErrorCode::PermissionPromptRequired {
                    // The prompt was emitted during the backend's host call. Do not have the
                    // outer frame dispatch ask for the same permission a second time.
                    error.asks = Some(Box::new(Asks::Nothing));
                }
                return with_class(error, class);
            }
        };
        BridgeError::new(code, message).with_details(json!({ "class": class }))
    }
}

/// The host call's error with the class added to its details; a prompt keeps what it had.
fn with_class(mut error: BridgeError, class: &str) -> BridgeError {
    if error.code == ExtensionErrorCode::PermissionPromptRequired {
        return error;
    }
    let mut details = match error.details.take() {
        Some(Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    };
    details.insert("class".to_owned(), Value::String(class.to_owned()));
    error.details = Some(Value::Object(details));
    error
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
