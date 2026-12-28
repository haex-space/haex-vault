//! Extension backends (spec 110, ADR-0030): a WebAssembly component in an extension's bundle
//! that haex-vault runs when the extension's frame asks. The backend has no right beyond its
//! extension's manifest: every host request goes through the same dispatch as the frame's.

pub mod caller;
pub mod clock;
pub mod dev_source;
pub mod effective;
pub mod error;
#[cfg(test)]
pub(crate) mod fixtures;
pub mod gate;
pub mod host_call;
pub mod host_runner;
pub mod install_check;
pub mod invoke;
pub mod limits;
pub mod runtime;
pub mod scheduler;
pub mod source;
#[cfg(test)]
pub(crate) mod test_support;

#[cfg(test)]
mod bounds_tests;
#[cfg(test)]
mod bundle_roundtrip_tests;
#[cfg(test)]
mod close_tests;
#[cfg(test)]
#[path = "effective_call_tests.rs"]
mod effective_call_tests;
#[cfg(test)]
mod host_call_asks_tests;
#[cfg(test)]
mod host_call_tests;
#[cfg(test)]
mod isolation_tests;
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod log_tests;
#[cfg(test)]
mod measure_tests;
#[cfg(test)]
mod user_wait_tests;
#[cfg(test)]
mod world_tests;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use self::clock::InvocationClock;
use self::effective::{device_total_ram, resolve_bounds};
use self::error::InvocationError;
use self::host_call::SessionBridge;
use self::limits::RunBounds;
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::error::BridgeError;
use crate::extensions::registry::backend_limits;

/// Where the handler of `extension_backend_call` lives, for the contract test of the allowlist.
pub const MODULE: &str = module_path!();

/// The longest `operation` the call takes.
const MAX_OPERATION: usize = 128;

/// `extension_backend_call` (contract `bridge-backend.md` §1): run the extension's backend for
/// the operation the frame names and answer its result. The frame session says whose backend; the
/// parameters never do.
pub fn call(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    call_with(ctx, params, &bounds_of(ctx))
}

/// The bounds this call runs under: what the user set on this device and confirmed at install
/// (spec 129); a development frame has the request of its project. A value that cannot be read is
/// the default, and what else is wrong is for the call to report.
pub(crate) fn bounds_of(ctx: &CallContext) -> RunBounds {
    let (extension, device) = (ctx.session.extension_id, ctx.device);
    let (own, confirmed) = if ctx.session.source.bundle().is_some() {
        ctx.db
            .read_blocking(move |q| {
                Ok((
                    backend_limits::own(q, extension, device)?,
                    backend_limits::confirmed(q, extension)?,
                ))
            })
            .unwrap_or_default()
    } else {
        let declared = dev_source::declared(ctx).ok();
        let request = declared.map(|(_, decl)| decl.resources).unwrap_or_default();
        (Default::default(), request)
    };
    resolve_bounds(own, confirmed, device_total_ram())
}

/// [`call`] with the bounds a test chooses: run, write what went wrong to the extension's log
/// (FR-021) and answer as the contract says.
pub(crate) fn call_with(
    ctx: &CallContext,
    params: &Value,
    bounds: &RunBounds,
) -> Result<Value, BridgeError> {
    let started = Instant::now();
    run_call(ctx, params, bounds).map_err(|error| {
        if loggable(&error) {
            let bridge = error.clone().into_bridge();
            let reached = reached(&error, bounds, started.elapsed());
            log_failure(ctx, error.class(), &bridge.message, reached);
        }
        error.into_bridge()
    })
}

/// Whether a failed invocation is written to the log. Not a call with nothing to run or with a
/// parameter that is wrong (the caller's own mistake, visible to it), and not a permission error:
/// the refused host call was logged where it was refused, and a prompt is a normal step.
fn loggable(error: &InvocationError) -> bool {
    !matches!(
        error,
        InvocationError::NoBackend
            | InvocationError::InvalidPayload(_)
            | InvocationError::Permission(_)
    )
}

/// One entry in the extension's own log, through the same function the extension's own
/// `extension_logging_write` uses: the class of what went wrong and a message that names nothing
/// internal. A failed write is not an error of the invocation.
pub(crate) fn log_failure(
    ctx: &CallContext,
    class: &str,
    message: &str,
    reached: Option<(&str, u64)>,
) {
    let mut metadata = json!({ "class": class });
    if let Some((limit, value)) = reached {
        metadata["limit"] = limit.into();
        metadata["value"] = value.into();
    }
    let _ = crate::extensions::logs::write(
        ctx,
        &json!({
            "level": "warn",
            "message": format!("backend: {message}"),
            "metadata": metadata,
        }),
    );
}

/// The bound a failed call ran into, by the name the settings use, and its value (spec 129,
/// FR-018). A call that was busy for its whole run time waited out that bound in the queue; one
/// refused at once did not.
fn reached(
    error: &InvocationError,
    bounds: &RunBounds,
    elapsed: Duration,
) -> Option<(&'static str, u64)> {
    let wall_clock_ms = u64::try_from(bounds.wall_clock.as_millis()).unwrap_or(u64::MAX);
    match error {
        InvocationError::Timeout => Some(("wallClockMs", wall_clock_ms)),
        InvocationError::Busy if elapsed >= bounds.wall_clock => {
            Some(("wallClockMs", wall_clock_ms))
        }
        InvocationError::OutOfCpu => Some(("fuel", bounds.fuel)),
        InvocationError::OutOfMemory => {
            Some(("memoryMib", bounds.memory_bytes as u64 / effective::MIB))
        }
        _ => None,
    }
}

/// Cancels every backend call when the vault session ends (FR-027, research R14): the token is
/// the vault gate's, fired by `request_close`. Spawn it once per session; it ends after the
/// cancel. Without it a call blocked in a host call would hold the drain until its own bound.
pub async fn cancel_on_close(
    token: tokio_util::sync::CancellationToken,
    host: Arc<crate::extensions::host::ExtensionHost>,
) {
    token.cancelled().await;
    host.backend_gate.cancel_all();
}

/// [`call`] with the bounds a test chooses.
pub(crate) fn run_call(
    ctx: &CallContext,
    params: &Value,
    bounds: &RunBounds,
) -> Result<Value, InvocationError> {
    let (operation, payload) = parameters(params)?;
    let clock = Arc::new(InvocationClock::new(Instant::now() + bounds.wall_clock));
    let deadline = clock.deadline();
    let extension = ctx.session.extension_id;
    source::check(ctx)?;
    if clock.expired() {
        return Err(InvocationError::Timeout);
    }
    // Inside the gate until the call is over: an update waits for it; a call that waits through
    // an update is cancelled because its frame may still refer to the previous bundle.
    let runtime = ctx.host.backends();
    let queue_bounds = runtime.queue_bounds();
    let entered = ctx.host.backend_gate.enter(
        extension,
        deadline,
        queue_bounds.waiting_per_extension,
        queue_bounds.waiting_device,
    )?;
    let _slot = runtime
        .scheduler()
        .acquire(extension, deadline, entered.cancel())?;
    let prepared = source::load(ctx, bounds)?;
    let session = Arc::clone(&ctx.session);
    invoke::run_for_frame(
        &prepared,
        Box::new(SessionBridge::with_cancel(
            ctx,
            Arc::clone(&clock),
            Arc::clone(entered.cancel()),
            bounds,
        )),
        bounds,
        &clock,
        entered.cancel(),
        Arc::new(move || session.is_open()),
        operation,
        payload,
    )
}

/// `{operation: string of 1 to 128 characters, payload?: any}`.
fn parameters(params: &Value) -> Result<(&str, &Value), InvocationError> {
    let invalid = |message: &str| InvocationError::InvalidPayload(message.to_owned());
    let Value::Object(object) = params else {
        return Err(invalid("the parameters must be an object"));
    };
    let operation = object
        .get("operation")
        .and_then(Value::as_str)
        .filter(|operation| !operation.is_empty() && operation.chars().count() <= MAX_OPERATION)
        .ok_or_else(|| invalid("operation must be a string of 1 to 128 characters"))?;
    Ok((operation, object.get("payload").unwrap_or(&Value::Null)))
}
