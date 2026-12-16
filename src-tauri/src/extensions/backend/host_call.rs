//! The one import of a backend: `host.call(method, params)` (spec 110, FR-005 to FR-008).
//!
//! It goes into the same dispatch as the frame's own call, with the frame session of the
//! invocation: the identity is the session's, never anything the guest passes. What a backend may
//! ask for is the list in `bridge/backend_methods.rs`; every other name, and every method that
//! opens a window or starts a backend, answers "not supported".

use std::sync::Arc;

use serde_json::Value;

use super::caller::HostBridge;
use super::clock::InvocationClock;
use super::error::InvocationError;
use crate::extensions::bridge::dispatch::{call_as_backend, CallContext};
use crate::extensions::error::{BridgeError, ExtensionErrorCode};

/// A backend's host calls, answered for the session of the frame that started the invocation.
pub struct SessionBridge {
    ctx: CallContext,
}

impl SessionBridge {
    pub fn new(ctx: &CallContext, clock: Arc<InvocationClock>) -> Self {
        let mut ctx = ctx.clone();
        ctx.backend_deadline = Some(clock);
        Self { ctx }
    }
}

impl HostBridge for SessionBridge {
    fn call(&mut self, method: &str, params: &str) -> Result<String, String> {
        let params: Value = serde_json::from_str(params).map_err(|_| {
            error_json(
                &InvocationError::InvalidPayload("the parameters are not JSON".to_owned())
                    .into_bridge(),
            )
        })?;
        call_as_backend(&self.ctx, method, &params)
            .map(|value| value.to_string())
            .map_err(|error| {
                if let Some(class) = refusal_class(&error) {
                    super::log_failure(&self.ctx, class, "a host call was refused");
                }
                error_json(&error)
            })
    }
}

/// A method the backend is not offered, or a denial: both are logged (FR-021). The prompt (1004)
/// is a normal step and is not.
fn refusal_class(error: &BridgeError) -> Option<&'static str> {
    match error.code {
        ExtensionErrorCode::NotSupported => Some("not_supported"),
        ExtensionErrorCode::PermissionDenied => Some("permission_denied"),
        ExtensionErrorCode::SecurityViolation => Some("security_violation"),
        _ => None,
    }
}

/// `{code, message, details?}` as text, the form the world's `err` carries.
fn error_json(error: &BridgeError) -> String {
    serde_json::to_string(error)
        .unwrap_or_else(|_| r#"{"code":3100,"message":"the answer cannot be written"}"#.to_owned())
}
