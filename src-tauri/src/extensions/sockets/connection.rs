//! The connect pipeline and the tasks of one WebSocket connection (spec 123 research R1, R6, R10).
//!
//! The host opens the TCP connection itself, to an address it checked ([`Gate::vet`], FR-013),
//! wraps it in TLS for `wss`, and hands the stream to the WebSocket handshake. A redirect answer
//! is followed by hand, every target checked again. Once open, a connection is two tasks: the
//! reader waits for room in its frame's window before it reads the next message, so a flooding
//! server is slowed through TCP; the writer sends what the extension queued.

use std::net::SocketAddr;
use std::sync::Arc;

use base64::Engine;
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use reqwest::header::HeaderMap;
use reqwest::Url;
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{client_async_with_config, WebSocketStream};
use uuid::Uuid;

use super::limits::{CLOSE_WAIT, MAX_MESSAGE};
use super::registry::{Shared, SocketState};
use crate::extensions::bridge::dispatch::Emit;
use crate::extensions::bridge::events::emit_to_frame;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use crate::extensions::flow::Flow;
use crate::extensions::host::ExtensionHost;
use crate::extensions::mail::connect::{tls, MailStream};
use crate::extensions::permissions::{Action, WebRequest};
use crate::extensions::web::{same_origin, CREDENTIAL_HEADERS, MAX_REDIRECTS};
use crate::extensions::web_address::{AddressResolver, Gate, Vetted};
use crate::net_class::AddressClass;

pub(super) const MESSAGE: &str = "web:socket-message";
pub(super) const CLOSE: &str = "web:socket-close";
pub(super) const ERROR: &str = "web:socket-error";

type Ws = WebSocketStream<MailStream>;

/// A handshake that did not succeed, the way the extension is told: no address, no server text.
pub(super) fn failed(reason: &str) -> BridgeError {
    BridgeError::new(ExtensionErrorCode::Web, "connection failed")
        .with_details(json!({ "reason": reason }))
}

/// A connection that was opened: the stream, what the server chose, and the address reached.
pub(super) struct Dialed {
    pub ws: Ws,
    pub protocol: Option<String>,
    /// The address as reached, with the class of the address connected to.
    pub connected: WebRequest,
}

/// The handshake request: the extension's headers on top of what a handshake needs. The host
/// sends no `Origin` (spec 123 Assumptions).
fn request(url: &Url, headers: &HeaderMap, protocols: &[String]) -> Result<Request, BridgeError> {
    let mut url = url.clone();
    url.set_fragment(None);
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|_| failed("handshake_failed"))?;
    for (name, value) in headers {
        request.headers_mut().append(name.clone(), value.clone());
    }
    if !protocols.is_empty() {
        let offered = protocols.join(", ");
        request.headers_mut().insert(
            "sec-websocket-protocol",
            offered.parse().map_err(|_| failed("handshake_failed"))?,
        );
    }
    Ok(request)
}

fn config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_MESSAGE))
}

/// Connects to the first reachable vetted address, with TLS for `wss`. Returns the stream and
/// the class of the address it reached.
async fn stream_to(url: &Url, vetted: &Vetted) -> Result<(MailStream, AddressClass), BridgeError> {
    let port = url
        .port_or_known_default()
        .ok_or_else(|| failed("handshake_failed"))?;
    for ip in &vetted.addresses {
        let Ok(tcp) = TcpStream::connect(SocketAddr::new(*ip, port)).await else {
            continue;
        };
        let _ = tcp.set_nodelay(true);
        let class = AddressClass::of_ip(*ip);
        if url.scheme() != "wss" {
            return Ok((MailStream::Plain(tcp), class));
        }
        let name = url.host().map(|h| h.to_string()).unwrap_or_default();
        let tls = tls(&name, tcp)
            .await
            .map_err(|_| failed("handshake_failed"))?;
        return Ok((MailStream::Tls(Box::new(tls)), class));
    }
    Err(failed("handshake_failed"))
}

/// The address a redirect leads to: `Location`, relative to the current one, as a socket address
/// (`http` and `https` are taken as `ws` and `wss`).
fn redirect_target(
    from: &Url,
    response: &tungstenite::http::Response<Option<Vec<u8>>>,
) -> Option<Url> {
    let location = response.headers().get("location")?.to_str().ok()?;
    let mut next = from.join(location).ok()?;
    let scheme = match next.scheme() {
        "http" => "ws",
        "https" => "wss",
        _ => return Some(next).filter(|n| matches!(n.scheme(), "ws" | "wss")),
    };
    next.set_scheme(scheme).ok()?;
    Some(next)
}

/// The sub-protocol the server chose; one that was not offered fails the handshake.
fn chosen(
    response: &tungstenite::http::Response<Option<Vec<u8>>>,
    offered: &[String],
) -> Result<Option<String>, BridgeError> {
    let Some(value) = response.headers().get("sec-websocket-protocol") else {
        return Ok(None);
    };
    let chosen = value
        .to_str()
        .map_err(|_| failed("handshake_failed"))?
        .trim();
    if offered.iter().any(|o| o == chosen) {
        Ok(Some(chosen.to_owned()))
    } else {
        Err(failed("handshake_failed"))
    }
}

/// Opens a connection to `url`: every address the host connects to is checked, the first one and
/// those of redirects. `Authorization`, `Cookie` and `Proxy-Authorization` stay behind when a
/// redirect changes the origin.
pub(super) async fn dial<R: AddressResolver>(
    mut url: Url,
    mut headers: HeaderMap,
    protocols: &[String],
    gate: &Gate<'_, R>,
) -> Result<Dialed, BridgeError> {
    for hop in 0..=MAX_REDIRECTS {
        let web =
            WebRequest::parse_socket(url.as_str()).ok_or_else(|| failed("handshake_failed"))?;
        let vetted = gate.vet(&Action::Connect, &web).await?;
        let (stream, class) = stream_to(&url, &vetted).await?;
        match client_async_with_config(request(&url, &headers, protocols)?, stream, Some(config()))
            .await
        {
            Ok((ws, response)) => {
                return Ok(Dialed {
                    ws,
                    protocol: chosen(&response, protocols)?,
                    connected: web.with_class(class),
                });
            }
            Err(tungstenite::Error::Http(response))
                if response.status().is_redirection() && hop < MAX_REDIRECTS =>
            {
                let next =
                    redirect_target(&url, &response).ok_or_else(|| failed("handshake_failed"))?;
                if !same_origin(&url, &next) {
                    for name in CREDENTIAL_HEADERS {
                        headers.remove(*name);
                    }
                }
                url = next;
            }
            Err(_) => return Err(failed("handshake_failed")),
        }
    }
    Err(failed("handshake_failed"))
}

/// What the tasks of one open connection need.
pub(super) struct Run {
    pub state: SocketState,
    pub handle: String,
    pub shared: Arc<Shared>,
    pub flow: Arc<Flow>,
    pub host: Arc<ExtensionHost>,
    pub emitter: Arc<dyn Emit>,
    pub extension_id: Uuid,
    pub frame: String,
}

/// How a read of the connection went on.
enum Next {
    Message {
        kind: &'static str,
        data: String,
    },
    /// The peer sent a close frame (its code, or 1005 for none).
    Closed(u16, String),
    /// A message larger than the limit arrived.
    TooLarge,
    /// The connection dropped without a close frame.
    Dropped,
}

impl Run {
    /// Sends an event of this connection to its frame, unless the connection was ended.
    fn emit(&self, event_type: &str, mut data: Value) -> bool {
        data["handle"] = json!(self.handle);
        self.shared.emit_if_live(|| {
            emit_to_frame(
                &*self.emitter,
                &self.host,
                self.extension_id,
                &self.frame,
                event_type,
                &data,
            );
        })
    }

    fn open_frames(&self) -> Vec<String> {
        match self.host.frames.get(&self.frame) {
            Some(session) if session.extension_id == self.extension_id => vec![self.frame.clone()],
            _ => Vec::new(),
        }
    }

    /// Waits for room in the window, reads the next message, waits for room for its size and
    /// counts it: the caller emits it right after.
    async fn next(&self, stream: &mut SplitStream<Ws>) -> Next {
        loop {
            self.flow
                .wait_for_room_async(|| self.open_frames(), 0)
                .await;
            let (kind, data, size) = match stream.next().await {
                None | Some(Err(tungstenite::Error::ConnectionClosed)) => return Next::Dropped,
                Some(Err(tungstenite::Error::Capacity(_))) => return Next::TooLarge,
                Some(Err(_)) => return Next::Dropped,
                Some(Ok(Message::Close(frame))) => {
                    return frame.map_or_else(
                        || Next::Closed(1005, String::new()),
                        |f| Next::Closed(u16::from(f.code), f.reason.to_string()),
                    )
                }
                Some(Ok(Message::Text(text))) => ("text", text.to_string(), text.len()),
                Some(Ok(Message::Binary(bytes))) => (
                    "binary",
                    base64::engine::general_purpose::STANDARD.encode(&bytes),
                    bytes.len(),
                ),
                Some(Ok(_)) => continue,
            };
            if size > MAX_MESSAGE {
                return Next::TooLarge;
            }
            let size = size as u64;
            self.flow
                .wait_for_room_async(|| self.open_frames(), size)
                .await;
            self.flow.sent_sized(&self.frame, size);
            return Next::Message { kind, data };
        }
    }
}

/// Reads until the peer answers the close we asked for (or the wait is over); what the peer
/// said, if anything.
async fn drain(stream: &mut SplitStream<Ws>) -> Option<(u16, String)> {
    let read = async {
        loop {
            match stream.next().await {
                Some(Ok(Message::Close(frame))) => {
                    return frame.map(|f| (u16::from(f.code), f.reason.to_string()))
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return None,
            }
        }
    };
    tokio::time::timeout(CLOSE_WAIT, read).await.ok().flatten()
}

/// The reader task: ends with the connection and tells the frame how.
async fn read(run: Arc<Run>, mut stream: SplitStream<Ws>) {
    loop {
        let next = tokio::select! {
            biased;
            () = run.shared.closing.cancelled() => {
                let peer = drain(&mut stream).await;
                let (code, reason) = peer.unwrap_or_else(|| run.shared.close_frame());
                run.emit(CLOSE, json!({ "code": code, "reason": reason }));
                break;
            }
            next = run.next(&mut stream) => next,
        };
        let more = match next {
            Next::Message { kind, data } => {
                run.emit(MESSAGE, json!({ "kind": kind, "data": data }))
            }
            Next::Closed(code, reason) => {
                run.emit(CLOSE, json!({ "code": code, "reason": reason }));
                false
            }
            Next::TooLarge => {
                run.emit(ERROR, json!({ "reason": "limit" }));
                run.shared
                    .request_close(1009, "message too large".to_owned());
                run.emit(
                    CLOSE,
                    json!({ "code": 1009, "reason": "message too large" }),
                );
                false
            }
            Next::Dropped => {
                run.emit(CLOSE, json!({ "code": 1006, "reason": "" }));
                false
            }
        };
        if !more {
            break;
        }
    }
    run.state.finish(&run.handle);
    run.shared.done.cancel();
}

/// The writer task: sends what the extension queued, then the close frame.
async fn write(
    run: Arc<Run>,
    mut sink: SplitSink<Ws, Message>,
    mut queued: mpsc::Receiver<Message>,
) {
    loop {
        tokio::select! {
            biased;
            () = run.shared.closing.cancelled() => break,
            () = run.shared.done.cancelled() => break,
            next = queued.recv() => {
                let Some(message) = next else { break };
                let sent = tokio::select! {
                    sent = sink.send(message) => sent,
                    () = run.shared.closing.cancelled() => return,
                };
                if sent.is_err() {
                    return;
                }
            }
        }
    }
    if run.shared.closing.is_cancelled() {
        // What the extension queued before it closed still goes out; after an end it does not.
        while run.shared.is_live() {
            let Ok(message) = queued.try_recv() else {
                break;
            };
            if tokio::time::timeout(CLOSE_WAIT, sink.send(message))
                .await
                .map_or(true, |r| r.is_err())
            {
                return;
            }
        }
        let (code, reason) = run.shared.close_frame();
        let frame = CloseFrame {
            code: CloseCode::from(code),
            reason: reason.into(),
        };
        let _ = tokio::time::timeout(CLOSE_WAIT, sink.send(Message::Close(Some(frame)))).await;
    }
    // The peer's close was answered by the library; this puts the answer on the wire.
    let _ = tokio::time::timeout(CLOSE_WAIT, sink.flush()).await;
    let _ = tokio::time::timeout(CLOSE_WAIT, run.shared.done.cancelled()).await;
}

/// Starts the two tasks of an open connection once `release` fires (the answer of `open` has
/// been given), on the app's runtime.
pub(super) fn start(
    run: Run,
    ws: Ws,
    queued: mpsc::Receiver<Message>,
    release: oneshot::Receiver<()>,
) {
    let run = Arc::new(run);
    let (sink, stream) = ws.split();
    tauri::async_runtime::spawn(write(Arc::clone(&run), sink, queued));
    tauri::async_runtime::spawn(async move {
        // A dropped sender is the same: the call failed and an end event ends the connection.
        let _ = release.await;
        read(run, stream).await;
    });
}
