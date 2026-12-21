//! The connect pipeline and the tasks of one WebSocket connection (spec 123 research R1, R6, R10).
//!
//! The host opens the TCP connection itself, to an address it checked ([`Gate::vet`], FR-013),
//! wraps it in TLS for `wss`, and hands the stream to the WebSocket handshake. A redirect answer
//! is followed by hand, every target checked again. Once open, a connection is two tasks: the
//! reader waits for room in its frame's window before it reads the next message, so a flooding
//! server is slowed through TCP; the writer sends what the extension queued.

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;

use base64::Engine;
use futures::stream::SplitStream;
use futures::StreamExt;
use reqwest::header::HeaderMap;
use reqwest::Url;
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::{ProtocolError, SubProtocolError};
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{client_async_with_config, WebSocketStream};
use uuid::Uuid;

use super::limits::{Timing, CLOSE_WAIT, MAX_MESSAGE};
use super::registry::{Shared, SocketState};
use super::writer::write;
use crate::extensions::bridge::dispatch::Emit;
use crate::extensions::bridge::events::emit_to_frame;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use crate::extensions::flow::Flow;
use crate::extensions::host::ExtensionHost;
use crate::extensions::mail::connect::{tls, MailStream};
use crate::extensions::permissions::{Action, Permission, WebRequest};
use crate::extensions::web::{same_origin, CREDENTIAL_HEADERS, MAX_REDIRECTS};
use crate::extensions::web_address::{AddressResolver, Gate, Vetted};
use crate::net_class::AddressClass;

pub(super) const MESSAGE: &str = "web:socket-message";
pub(super) const CLOSE: &str = "web:socket-close";
pub(super) const ERROR: &str = "web:socket-error";

pub(super) type Ws = WebSocketStream<MailStream>;

/// Reads the extension's `web` grants as they are now.
pub(super) type Reload = dyn Fn() -> Pin<Box<dyn Future<Output = Result<Vec<Permission>, BridgeError>> + Send>>
    + Send
    + Sync;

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
        let tls = tls(tls_name(url), tcp)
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

/// The name TLS verifies the certificate for: an IPv6 address without the brackets the URL
/// writes around it.
pub(super) fn tls_name(url: &Url) -> &str {
    url.host_str()
        .map(|h| h.trim_start_matches('[').trim_end_matches(']'))
        .unwrap_or_default()
}

/// Opens a connection to `url`: every address the host connects to is checked, the first one and
/// those of redirects, each against the grants as they are then (`grants` reads them again for a
/// redirect). `Authorization`, `Cookie` and `Proxy-Authorization` stay behind when a redirect
/// changes the origin.
pub(super) async fn dial<R: AddressResolver>(
    mut url: Url,
    mut headers: HeaderMap,
    protocols: &[String],
    first: Vec<Permission>,
    device: Uuid,
    resolver: &R,
    grants: &Reload,
) -> Result<Dialed, BridgeError> {
    let (mut current, mut offered) = (first, protocols);
    for hop in 0..=MAX_REDIRECTS {
        let gate = Gate {
            grants: &current,
            device,
            resolver,
        };
        let web =
            WebRequest::parse_socket(url.as_str()).ok_or_else(|| failed("handshake_failed"))?;
        let vetted = gate.vet(&Action::Connect, &web).await?;
        let (stream, class) = stream_to(&url, &vetted).await?;
        match client_async_with_config(request(&url, &headers, offered)?, stream, Some(config()))
            .await
        {
            Ok((ws, response)) => {
                return Ok(Dialed {
                    ws,
                    protocol: chosen(&response, offered)?,
                    connected: web.with_class(class),
                });
            }
            // A server may select none of the sub-protocols offered; the library calls that a
            // failure, so the same address is asked again with none offered.
            Err(tungstenite::Error::Protocol(ProtocolError::SecWebSocketSubProtocolError(
                SubProtocolError::NoSubProtocol,
            ))) if !offered.is_empty() => offered = &[],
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
                // A grant withdrawn while the handshake was pending counts for the next hop.
                current = grants().await?;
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
    pub timing: Timing,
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
    /// The peer broke the protocol after the handshake.
    Protocol,
    /// The window was full and the frame acknowledged nothing for [`Timing::no_ack`].
    Starved,
    /// Nothing came from the peer, no pong either, for [`Timing::silent`].
    Silent,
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

    /// Waits for room for an event of `bytes` bytes; `false` when the window stayed full and the
    /// frame acknowledged nothing for [`Timing::no_ack`] (spec 123 FR-022). An acknowledgement
    /// that does not make room yet starts the time anew.
    async fn room(&self, bytes: u64) -> bool {
        loop {
            let acknowledged = self.flow.acknowledgements();
            let wait = self.flow.wait_for_room_async(|| self.open_frames(), bytes);
            match tokio::time::timeout(self.timing.no_ack, wait).await {
                Ok(()) => return true,
                Err(_) if self.flow.acknowledgements() != acknowledged => {}
                Err(_) => return false,
            }
        }
    }

    /// Waits for room in the window, reads the next message, waits for room for its size and
    /// counts it: the caller emits it right after. A frame of any kind from the peer, a pong
    /// included, is the sign of life [`Timing::silent`] waits for; it runs only while the host
    /// reads.
    async fn next(&self, stream: &mut SplitStream<Ws>) -> Next {
        loop {
            if !self.room(0).await {
                return Next::Starved;
            }
            let read = match tokio::time::timeout(self.timing.silent, stream.next()).await {
                Ok(read) => read,
                Err(_) => return Next::Silent,
            };
            let (kind, data, size) = match read {
                None | Some(Err(tungstenite::Error::ConnectionClosed)) => return Next::Dropped,
                Some(Err(tungstenite::Error::Capacity(_))) => return Next::TooLarge,
                Some(Err(tungstenite::Error::Protocol(_) | tungstenite::Error::Utf8(_))) => {
                    return Next::Protocol
                }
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
            if !self.room(size).await {
                return Next::Starved;
            }
            self.flow.sent_sized(&self.frame, size);
            return Next::Message { kind, data };
        }
    }
}

/// What the peer did when the host asked it to close.
enum Peer {
    /// It answered with a close frame (its code, or 1005 for none).
    Answered(u16, String),
    /// It dropped the connection or did not answer in time.
    Silent,
}

/// Reads until the peer answers the close we asked for (or the wait is over).
async fn drain(stream: &mut SplitStream<Ws>, deadline: tokio::time::Instant) -> Peer {
    let read = async {
        loop {
            match stream.next().await {
                Some(Ok(Message::Close(frame))) => {
                    return frame.map_or_else(
                        || Peer::Answered(1005, String::new()),
                        |f| Peer::Answered(u16::from(f.code), f.reason.to_string()),
                    )
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return Peer::Silent,
            }
        }
    };
    tokio::time::timeout_at(deadline, read)
        .await
        .unwrap_or(Peer::Silent)
}

/// The reader task: ends with the connection and tells the frame how.
async fn read(run: Arc<Run>, mut stream: SplitStream<Ws>) {
    loop {
        let next = tokio::select! {
            biased;
            () = run.shared.closing.cancelled() => {
                let deadline = run
                    .shared
                    .close_deadline
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .unwrap_or_else(|| tokio::time::Instant::now() + CLOSE_WAIT);
                let _ = tokio::time::timeout_at(deadline, run.shared.writer_done.cancelled()).await;
                let (code, reason) = match drain(&mut stream, deadline).await {
                    Peer::Answered(code, reason) => (code, reason),
                    Peer::Silent => (1006, String::new()),
                };
                run.emit(CLOSE, json!({ "code": code, "reason": reason }));
                break;
            }
            () = run.shared.broken.cancelled() => {
                run.emit(CLOSE, json!({ "code": 1006, "reason": "" }));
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
            Next::Protocol => {
                run.emit(ERROR, json!({ "reason": "handshake_failed" }));
                run.emit(CLOSE, json!({ "code": 1006, "reason": "" }));
                false
            }
            Next::Starved => {
                run.emit(ERROR, json!({ "reason": "timed_out" }));
                run.shared.request_close(1001, "idle".to_owned());
                run.emit(CLOSE, json!({ "code": 1001, "reason": "idle" }));
                false
            }
            Next::Silent => {
                run.emit(ERROR, json!({ "reason": "timed_out" }));
                run.shared.request_close(1001, "no answer".to_owned());
                run.emit(CLOSE, json!({ "code": 1006, "reason": "" }));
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
