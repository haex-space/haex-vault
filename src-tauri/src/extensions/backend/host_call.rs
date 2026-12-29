//! The one import of a backend: `host.call(method, params)` (spec 110, FR-005 to FR-008).
//!
//! It goes into the same dispatch as the frame's own call, with the frame session of the
//! invocation: the identity is the session's, never anything the guest passes. A backend may call
//! every method its frame may (`bridge/backend_methods.rs`); only starting a backend, and a name
//! that is no method, answer "not supported". Each call is bounded by the host runner
//! (`host_runner.rs`).

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::Value;

use super::caller::HostBridge;
use super::clock::InvocationClock;
use super::error::InvocationError;
use super::host_runner::{end_registered, HostRunner};
use super::limits::RunBounds;
use crate::extensions::bridge::dispatch::{call_as_backend, CallContext};
use crate::extensions::error::{Asks, BridgeError, ExtensionErrorCode};

/// A backend's host calls, answered for the session of the frame that started the invocation.
pub struct SessionBridge {
    ctx: CallContext,
    runner: HostRunner,
    /// The first refusal (a denial or a prompt) has been answered; the guest's own bookkeeping
    /// (`Caller::note_error`) keeps the first one too, so the two stay about the same call.
    refused: bool,
    /// What the question of that refusal names, when it was a prompt (see `take_prompt_asks`).
    prompt_asks: Option<Box<Asks>>,
}

impl SessionBridge {
    /// For a test that never cancels: the default bounds and a flag nobody sets.
    pub fn new(ctx: &CallContext, clock: Arc<InvocationClock>) -> Self {
        Self::with_cancel(
            ctx,
            clock,
            Arc::new(AtomicBool::new(false)),
            &RunBounds::DEFAULT,
        )
    }

    /// The bridge of one invocation: `cancel` is the flag of its gate entry, so an update, a
    /// disable, a removal and the vault's close end a host call that waits.
    pub fn with_cancel(
        ctx: &CallContext,
        clock: Arc<InvocationClock>,
        cancel: Arc<AtomicBool>,
        bounds: &RunBounds,
    ) -> Self {
        let mut ctx = ctx.clone();
        ctx.backend_deadline = Some(Arc::clone(&clock));
        let runner = HostRunner::new(
            &ctx,
            clock,
            cancel,
            bounds.user_wait,
            Arc::new(call_as_backend),
            Arc::new(end_registered),
        );
        Self {
            ctx,
            runner,
            refused: false,
            prompt_asks: None,
        }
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
        match self.runner.call(method, &params) {
            Ok(value) => Ok(value.to_string()),
            Err(error) => {
                if let Some(class) = refusal_class(&error) {
                    super::log_failure(&self.ctx, class, "a host call was refused", None);
                }
                let prompt = error.code == ExtensionErrorCode::PermissionPromptRequired;
                if !self.refused && (prompt || error.code == ExtensionErrorCode::PermissionDenied) {
                    self.refused = true;
                    self.prompt_asks = if prompt { error.asks.clone() } else { None };
                }
                Err(error_json(&error))
            }
        }
    }

    fn take_prompt_asks(&mut self) -> Option<Box<Asks>> {
        self.prompt_asks.take()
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
