//! The bridge calls for a WebSocket (spec 123, `contracts/bridge-methods.md`): `open`, `send`,
//! `ack` and `close`. `open` is the only one that needs a permission, `web` / `connect` on the
//! address and the class grant of FR-012; the other three prove themselves by the handle, which
//! only the frame that opened it can use. None of them is for a backend (FR-020).
//!
//! A backend of the extension cannot use them: a connection ends with its frame, so one opened
//! for a backend would end with nothing to own it (`bridge/backend_methods.rs`).

use std::sync::Arc;

use base64::Engine;
use reqwest::header::HeaderName;
use reqwest::Url;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

use super::connection::{dial, failed, start, Reload, Run};
use super::limits::{HANDSHAKE, MAX_MESSAGE, MAX_PROTOCOLS, MAX_PROTOCOL_BYTES, QUEUED_SENDS};
use super::registry::Refused;
use crate::extensions::bridge::blocking::block_on;
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use crate::extensions::permissions::{Action, Decision, WebRequest};
use crate::extensions::sql::exec::limits_of;
use crate::extensions::web::{decide, parse_headers};
use crate::extensions::web_address::{grants_of, SystemResolver};

pub const MODULE: &str = module_path!();

/// Headers an extension cannot set on a handshake: the host's, on top of the fixed ones of HTTP.
const FIXED_HEADERS: &[&str] = &[
    "origin",
    "sec-websocket-key",
    "sec-websocket-version",
    "sec-websocket-protocol",
    "sec-websocket-extensions",
];

fn invalid(message: &str) -> BridgeError {
    BridgeError::new(ExtensionErrorCode::Validation, message)
}

/// The one answer for a handle that is not this frame's or is not open: the same for both.
fn no_such_connection() -> BridgeError {
    BridgeError::new(ExtensionErrorCode::NotFound, "no such connection")
}

/// The connection was ended while it opened: the frame, the extension, the grant or the vault is
/// gone, so nobody reads this answer.
fn ended() -> BridgeError {
    BridgeError::new(ExtensionErrorCode::Cancelled, "connection ended")
}

fn over_limit(message: &str) -> BridgeError {
    BridgeError::new(ExtensionErrorCode::LimitExceeded, message)
        .with_details(json!({ "reason": "limit" }))
}

fn text<'a>(params: &'a Value, name: &str) -> Result<&'a str, BridgeError> {
    params
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(&format!("{name} must be a string")))
}

/// The offered sub-protocols: at most 16 tokens of at most 64 bytes, each a valid token.
fn protocols(params: &Value) -> Result<Vec<String>, BridgeError> {
    let Some(given) = params.get("protocols").filter(|p| !p.is_null()) else {
        return Ok(Vec::new());
    };
    let given = given
        .as_array()
        .filter(|list| list.len() <= MAX_PROTOCOLS)
        .ok_or_else(|| invalid("protocols must be a list of at most 16"))?;
    given
        .iter()
        .map(|token| {
            token
                .as_str()
                .filter(|t| {
                    !t.is_empty()
                        && t.len() <= MAX_PROTOCOL_BYTES
                        && HeaderName::from_bytes(t.as_bytes()).is_ok()
                })
                .map(str::to_owned)
                .ok_or_else(|| invalid("protocol is not a valid token"))
        })
        .collect()
}

/// `extension_web_socket_open`: `{url, protocols?, headers?}` → `{handle, protocol}`.
pub fn open(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let url = Url::parse(text(params, "url")?).map_err(|_| invalid("url is not an address"))?;
    if !matches!(url.scheme(), "ws" | "wss") {
        return Err(invalid("only ws and wss"));
    }
    let protocols = protocols(params)?;
    let headers = parse_headers(params, FIXED_HEADERS)?;
    let (extension_id, frame) = (ctx.session.extension_id, ctx.session.frame.clone());
    // Noted first: an end event of this frame, extension or the vault from now on refuses the
    // connection even if it comes before the connection is registered.
    let epoch = ctx.host.sockets.epoch();
    let limits = ctx
        .db
        .read_blocking(move |q| limits_of(q, extension_id))
        .map_err(|_| BridgeError::new(ExtensionErrorCode::Database, "database unavailable"))?;
    let bound = HANDSHAKE.min(std::time::Duration::from_millis(limits.timeout_ms.max(1)));

    let requested =
        WebRequest::parse_socket(url.as_str()).ok_or_else(|| invalid("url is not an address"))?;
    let opening = ctx
        .host
        .sockets
        .begin(epoch, extension_id, &frame, requested)
        .map_err(|refused| match refused {
            Refused::Limit => over_limit("too many connections"),
            Refused::Ended => ended(),
        })?;
    let grants = grants_of(&ctx.db, &ctx.host, extension_id, ctx.device)?;
    let device = ctx.device;
    // A redirect reads the grants again, on a thread that may block.
    let (db, host) = (ctx.db.clone(), Arc::clone(&ctx.host));
    let reload: Arc<Reload> = Arc::new(move || {
        let (db, host) = (db.clone(), Arc::clone(&host));
        Box::pin(async move {
            tauri::async_runtime::spawn_blocking(move || {
                grants_of(&db, &host, extension_id, device)
            })
            .await
            .map_err(|_| failed("handshake_failed"))?
        })
    });
    // The handshake runs on the app's runtime, where the connection's tasks will run too, and
    // ends when the connection is ended meanwhile.
    let closing = opening.shared.closing.clone();
    let dialing = tauri::async_runtime::spawn(async move {
        tokio::select! {
            () = closing.cancelled() => Err(ended()),
            done = tokio::time::timeout(
                bound,
                dial(url, headers, &protocols, grants, device, &SystemResolver, &*reload),
            ) => done.unwrap_or_else(|_| Err(failed("timed_out"))),
        }
    });
    let dialed = block_on(dialing).map_err(|_| failed("handshake_failed"))??;

    // The grant and the frame are checked once more: either may be gone since the handshake
    // began, and then nothing is returned (FR-010). A withdrawal that comes after the grants
    // are read ends the connection through the sweep, or fails the opening below.
    let revision = ctx.host.sockets.revision();
    let grants = grants_of(&ctx.db, &ctx.host, extension_id, ctx.device)?;
    let owned = ctx
        .host
        .frames
        .get(&frame)
        .is_some_and(|s| s.extension_id == extension_id);
    if !owned
        || opening.shared.closing.is_cancelled()
        || decide(&grants, ctx.device, &Action::Connect, &dialed.connected) != Decision::Allow
    {
        return Err(ended());
    }

    let (queue, queued) = mpsc::channel::<Message>(QUEUED_SENDS);
    let (release, released) = oneshot::channel();
    let run = Run {
        state: ctx.host.sockets.clone(),
        handle: opening.handle.clone(),
        shared: Arc::clone(&opening.shared),
        flow: Arc::clone(&opening.flow),
        host: Arc::clone(&ctx.host),
        emitter: Arc::clone(&ctx.emitter),
        extension_id,
        frame,
        timing: ctx.host.sockets.timing(),
    };
    let handle = opening.handle.clone();
    let connected: WebRequest = dialed.connected.clone();
    if !opening.open(revision, connected, queue) {
        return Err(ended());
    }
    start(run, dialed.ws, queued, released);
    // The reader only starts now: the events of the handle follow its answer.
    let _ = release.send(());
    Ok(json!({ "handle": handle, "protocol": dialed.protocol.unwrap_or_default() }))
}

/// The connection `params.handle` of the calling frame.
fn connection(ctx: &CallContext, params: &Value) -> Result<super::registry::Found, BridgeError> {
    ctx.host
        .sockets
        .get(
            ctx.session.extension_id,
            &ctx.session.frame,
            text(params, "handle")?,
        )
        .filter(|found| !found.shared.closing.is_cancelled())
        .ok_or_else(no_such_connection)
}

/// `extension_web_socket_send`: `{handle, kind: "text" | "binary", data}` (binary as base64).
pub fn send(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let found = connection(ctx, params)?;
    let data = text(params, "data")?;
    let message = match text(params, "kind")? {
        "text" if data.len() <= MAX_MESSAGE => Message::text(data),
        "binary" if data.len() <= MAX_MESSAGE / 3 * 4 + 4 => Message::binary(
            base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|_| invalid("data must be base64"))?,
        ),
        "text" | "binary" => return Err(over_limit("message too large")),
        _ => return Err(invalid("kind is text or binary")),
    };
    if message.len() > MAX_MESSAGE {
        return Err(over_limit("message too large"));
    }
    found
        .outgoing
        .try_send(message)
        .map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => {
                over_limit("too many messages waiting to be sent")
            }
            mpsc::error::TrySendError::Closed(_) => no_such_connection(),
        })?;
    Ok(json!({}))
}

/// `extension_web_socket_ack`: `{handle, count}`: the frame handed `count` messages on.
pub fn ack(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let found = connection(ctx, params)?;
    let count = params
        .get("count")
        .and_then(Value::as_u64)
        .filter(|count| *count >= 1)
        .ok_or_else(|| invalid("count is at least 1"))?;
    found.flow.acknowledge(&ctx.session.frame, count);
    Ok(json!({}))
}

/// `extension_web_socket_close`: `{handle, code?, reason?}`. Idempotent while the connection is
/// closing; once it is closed the handle is gone.
pub fn close(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError> {
    let found = ctx
        .host
        .sockets
        .get(
            ctx.session.extension_id,
            &ctx.session.frame,
            text(params, "handle")?,
        )
        .ok_or_else(no_such_connection)?;
    let code = match params.get("code").filter(|c| !c.is_null()) {
        None => 1000,
        Some(code) => code
            .as_u64()
            .and_then(|c| u16::try_from(c).ok())
            .filter(|c| *c == 1000 || (3000..=4999).contains(c))
            .ok_or_else(|| invalid("code is 1000 or 3000 to 4999"))?,
    };
    let reason = match params.get("reason").filter(|r| !r.is_null()) {
        None => "",
        // A close frame carries 125 bytes, two of them the code.
        Some(reason) => reason
            .as_str()
            .filter(|r| r.len() <= 123)
            .ok_or_else(|| invalid("reason is a string of at most 123 bytes"))?,
    };
    found.shared.request_close(code, reason.to_owned());
    Ok(json!({}))
}
