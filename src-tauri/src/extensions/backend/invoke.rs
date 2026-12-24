//! One invocation of a backend: a fresh instance, bounded in time, fuel and memory (spec 110,
//! FR-001, FR-009 to FR-012, FR-016).
//!
//! The store and the instance are dropped when `run` returns, so nothing of one call is there
//! in the next (stateless). A trap never leaves this function: it is classified into an
//! [`InvocationError`] and the host goes on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};
use wasmtime::{Store, Trap, UpdateDeadline};

use super::caller::{Caller, HostBridge};
use super::clock::InvocationClock;
use super::error::InvocationError;
use super::limits::RunBounds;
use super::runtime::Prepared;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};

/// The longest message of a component we pass on; a longer one is cut.
const MAX_FAILURE_MESSAGE: usize = 1024;

/// Run `handle` once for the call `name` with `payload`, through `bridge` for its host calls,
/// and end by the deadline of `clock`.
pub fn run(
    prepared: &Prepared,
    bridge: Box<dyn HostBridge>,
    bounds: &RunBounds,
    clock: &Arc<InvocationClock>,
    cancel: &Arc<AtomicBool>,
    name: &str,
    payload: &Value,
) -> Result<Value, InvocationError> {
    run_for_frame(
        prepared,
        bridge,
        bounds,
        clock,
        cancel,
        Arc::new(|| true),
        name,
        payload,
    )
}

/// [`run`] for a call that belongs to a frame: when `frame_open` says the frame has closed, the
/// invocation ends with `cancelled` at the next tick (spec 110 FR-029). `cancel` stays the
/// extension-wide flag of an update, a disable or a removal.
#[allow(clippy::too_many_arguments)]
pub fn run_for_frame(
    prepared: &Prepared,
    bridge: Box<dyn HostBridge>,
    bounds: &RunBounds,
    clock: &Arc<InvocationClock>,
    cancel: &Arc<AtomicBool>,
    frame_open: Arc<dyn Fn() -> bool + Send + Sync>,
    name: &str,
    payload: &Value,
) -> Result<Value, InvocationError> {
    let payload_text = serde_json::to_string(payload)
        .map_err(|_| InvocationError::InvalidPayload("the payload is not JSON".to_owned()))?;
    if payload_text.len() > bounds.max_payload {
        return Err(InvocationError::InvalidPayload(
            "the payload is too large".to_owned(),
        ));
    }
    let invocation = json!({ "kind": "call", "name": name, "payload": payload }).to_string();

    if clock.expired() {
        return Err(InvocationError::Timeout);
    }
    let mut store = Store::new(
        &prepared.engine,
        Caller::new(bounds, Arc::clone(clock), bridge),
    );
    store.limiter(|caller| &mut caller.limiter);
    // The epoch callback looks at the clock and at the cancel flag every tick; that is what makes
    // the wall clock exact to a tick and lets an update end a call.
    store.set_epoch_deadline(1);
    let cancelled = cancel.clone();
    let epoch_clock = Arc::clone(clock);
    let epoch_frame_open = Arc::clone(&frame_open);
    store.epoch_deadline_callback(move |_| {
        if cancelled.load(Ordering::Acquire) || !epoch_frame_open() {
            return Err(wasmtime::Error::new(Cancelled));
        }
        if epoch_clock.expired() {
            return Ok(UpdateDeadline::Interrupt);
        }
        Ok(UpdateDeadline::Continue(1))
    });
    store
        .set_fuel(bounds.fuel)
        .map_err(|_| InvocationError::BackendFailure("the backend stopped".to_owned()))?;

    let outcome = call_handle(prepared, &mut store, &invocation);
    let refusal = store.data_mut().refusal.take();
    let prompt_asks = store.data_mut().bridge.take_prompt_asks();
    let refused_memory = store.data().limiter.refused();
    let outcome = if cancel.load(Ordering::Acquire) || !frame_open() {
        Err(wasmtime::Error::new(Cancelled))
    } else if clock.expired() {
        Err(wasmtime::Error::new(DeadlineExceeded))
    } else {
        outcome
    };
    let outcome = match outcome {
        Ok(Ok(text)) => result_value(&text, bounds).map(Ok),
        Ok(Err(message)) => Ok(Err(message)),
        Err(error) => Err(classify(&error, refused_memory)),
    };
    // A prompt or a denial the backend met decides how a failed invocation ends: the caller
    // repeats after the answer (research R7). A result stands.
    match (outcome, refusal) {
        (Ok(Ok(value)), _) => Ok(value),
        (Err(InvocationError::Cancelled), _) => Err(InvocationError::Cancelled),
        (Ok(Err(_)) | Err(_), Some(refusal)) => {
            let mut error = BridgeError::new(code_of(refusal.code), refusal.message);
            error.details = refusal.details;
            // The question is about what a frame's own call would have asked about (a shell's
            // canonical path), not about the name the guest used; the guest never sees it.
            error.asks = prompt_asks;
            Err(InvocationError::Permission(error))
        }
        (Ok(Err(message)), None) => Err(InvocationError::BackendFailure(cut(message))),
        (Err(error), None) => Err(error),
    }
}

fn call_handle(
    prepared: &Prepared,
    store: &mut Store<Caller>,
    invocation: &str,
) -> wasmtime::Result<Result<String, String>> {
    let instance = prepared.pre.instantiate(&mut *store)?;
    let handle =
        instance.get_typed_func::<(String,), (Result<String, String>,)>(&mut *store, "handle")?;
    let (result,) = handle.call(&mut *store, (invocation.to_owned(),))?;
    Ok(result)
}

/// The error the epoch callback raises when the extension is being updated, disabled or removed.
#[derive(Debug)]
struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the backend was stopped")
    }
}

impl std::error::Error for Cancelled {}

#[derive(Debug)]
struct DeadlineExceeded;

impl std::fmt::Display for DeadlineExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the backend invocation deadline expired")
    }
}

impl std::error::Error for DeadlineExceeded {}

/// What a trap or an instantiation failure means for the caller.
fn classify(error: &wasmtime::Error, refused_memory: bool) -> InvocationError {
    if error.downcast_ref::<Cancelled>().is_some() {
        return InvocationError::Cancelled;
    }
    if error.downcast_ref::<DeadlineExceeded>().is_some() {
        return InvocationError::Timeout;
    }
    match error.downcast_ref::<Trap>() {
        Some(Trap::OutOfFuel) => InvocationError::OutOfCpu,
        Some(Trap::Interrupt) => InvocationError::Timeout,
        _ if refused_memory => InvocationError::OutOfMemory,
        _ => InvocationError::BackendFailure("the backend stopped".to_owned()),
    }
}

fn result_value(text: &str, bounds: &RunBounds) -> Result<Value, InvocationError> {
    if text.len() > bounds.max_result {
        return Err(InvocationError::ResultTooLarge);
    }
    serde_json::from_str(text).map_err(|_| InvocationError::InvalidResult)
}

fn cut(mut message: String) -> String {
    if message.len() > MAX_FAILURE_MESSAGE {
        let mut end = MAX_FAILURE_MESSAGE;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        message.truncate(end);
    }
    message
}

fn code_of(code: u16) -> ExtensionErrorCode {
    if code == ExtensionErrorCode::PermissionPromptRequired.as_u16() {
        ExtensionErrorCode::PermissionPromptRequired
    } else {
        ExtensionErrorCode::PermissionDenied
    }
}

#[cfg(test)]
#[path = "invoke_tests.rs"]
mod tests;
