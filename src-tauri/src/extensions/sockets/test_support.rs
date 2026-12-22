//! What the socket tests need: the bridge fixture of the shell tests and a local WebSocket
//! server that can behave in the ways the specs ask for (echo, flood, redirect, close with a
//! code, choose a sub-protocol, never answer the handshake).

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

use crate::extensions::bridge::dispatch::{call, CallContext, Emit};
use crate::extensions::bridge::events::FRAME_EVENT;
use crate::extensions::commands::permissions::{set, PermissionSetArgs};
use crate::extensions::error::BridgeError;
use crate::extensions::host::ExtensionHost;
use crate::extensions::permissions::{Permission, PermissionKind};
use crate::extensions::registry::effective::effective_bundle;
use crate::extensions::registry::install::install;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::{VaultDb, VaultGate};

/// Only a guard against a hanging test: every wait ends on an event of the host.
pub(super) const PATIENCE: Duration = Duration::from_secs(30);

/// The frame events the host sent to haex-vault's window.
#[derive(Default)]
pub(super) struct Recorded {
    events: Mutex<Vec<(String, Value)>>,
}

impl Emit for Recorded {
    fn emit(&self, event: &str, payload: Value) {
        self.events
            .lock()
            .unwrap()
            .push((event.to_owned(), payload));
    }
}

impl Recorded {
    /// The `data` of every event of `kind` that `frame` got for `handle`, in order.
    pub fn of(&self, frame: &str, kind: &str, handle: &str) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, p)| {
                e == FRAME_EVENT
                    && p["type"] == kind
                    && p["frame"] == frame
                    && p["data"]["handle"] == handle
            })
            .map(|(_, p)| p["data"].clone())
            .collect()
    }

    /// The payload of every window event named `event` (not a frame event), in order.
    pub fn named(&self, event: &str) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == event)
            .map(|(_, p)| p.clone())
            .collect()
    }

    /// Every event of `frame`, whatever it is about, as `(type, data)`.
    pub fn all_of(&self, frame: &str) -> Vec<(String, Value)> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, p)| e == FRAME_EVENT && p["frame"] == frame)
            .map(|(_, p)| {
                (
                    p["type"].as_str().unwrap_or_default().to_owned(),
                    p["data"].clone(),
                )
            })
            .collect()
    }

    /// Waits until `done` holds; it reads the events itself.
    pub fn wait_until(&self, what: &str, mut done: impl FnMut() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < PATIENCE, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

pub(super) struct Setup {
    pub _dir: tempfile::TempDir,
    pub vault: VaultDb,
    pub recorded: Arc<Recorded>,
    pub host: Arc<ExtensionHost>,
    pub notes: CallContext,
    pub minimal: CallContext,
}

fn installed(vault: &VaultDb, fixture: &str, device: Uuid) -> (Uuid, Uuid) {
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/extension_bundles")
            .join(fixture),
    )
    .unwrap();
    let extension = install(vault, &bytes, vec![], false, device, 1)
        .unwrap()
        .ids
        .extension_id;
    let bundle = vault
        .read_blocking(move |q| effective_bundle(q, extension).map_err(Into::into))
        .unwrap()
        .unwrap()
        .bundle_id;
    (extension, bundle)
}

pub(super) fn setup() -> Setup {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()[0]
        .vault_device_uuid;
    let host = Arc::new(ExtensionHost::default());
    let recorded = Arc::new(Recorded::default());
    let context = |(extension, bundle): (Uuid, Uuid)| CallContext {
        db: vault.clone(),
        host: Arc::clone(&host),
        session: host.frames.open(extension, bundle, "tab"),
        device,
        backend_deadline: None,
        emitter: Arc::clone(&recorded) as Arc<dyn Emit>,
    };
    let notes = context(installed(&vault, "good-notes-like.xt", device));
    let minimal = context(installed(&vault, "good-minimal.xt", device));
    Setup {
        _dir: dir,
        vault,
        recorded,
        host,
        notes,
        minimal,
    }
}

impl Setup {
    /// A second frame (another tab) of the extension `of` belongs to.
    pub fn another_frame(&self, of: &CallContext) -> CallContext {
        let crate::extensions::bridge::frames::FrameSource::Bundle(bundle) = &of.session.source
        else {
            panic!("a bundle frame");
        };
        CallContext {
            session: self
                .host
                .frames
                .open(of.session.extension_id, *bundle, "tab-2"),
            ..of.clone()
        }
    }

    /// Remembers a `web` permission for `ctx`'s extension on this device.
    pub fn grant(&self, ctx: &CallContext, action: &str, target: &str, status: &str) {
        set(
            &self.vault,
            ctx.device,
            PermissionSetArgs {
                extension_id: ctx.session.extension_id.to_string(),
                kind: "web".into(),
                action: action.into(),
                target: target.into(),
                status: status.into(),
                replaces: None,
            },
            2,
        )
        .unwrap();
    }

    /// Allows `connect` to the loopback server on `port`.
    pub fn allow(&self, ctx: &CallContext, port: u16) {
        self.grant(
            ctx,
            "connect",
            &format!("loopback+http://127.0.0.1:{port}/*"),
            "granted",
        );
    }

    /// Opens a connection to `server` as `ctx`; its handle.
    pub fn open(&self, ctx: &CallContext, server: &Server) -> String {
        self.open_with(ctx, json!({ "url": server.url() })).unwrap()["handle"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub fn open_with(&self, ctx: &CallContext, params: Value) -> Result<Value, BridgeError> {
        call(ctx, "extension_web_socket_open", &params)
    }
}

pub(super) fn code(result: &Result<Value, BridgeError>) -> u16 {
    result.as_ref().map_or_else(|e| e.code.as_u16(), |_| 0)
}

/// Remembered `connect` grants for the loopback servers on `ports`, on `device`.
pub(super) fn grants_for(ports: &[u16], device: Uuid) -> Vec<Permission> {
    ports
        .iter()
        .map(|port| {
            let target = format!("loopback+http://127.0.0.1:{port}/*");
            Permission::from_row(
                "web",
                "connect",
                &target,
                "granted",
                PermissionKind::Web.scope_for(&target, device),
            )
            .expect("a grant")
        })
        .collect()
}

/// What a test server does with a connection.
#[derive(Clone, Copy, Debug)]
pub(super) enum Behavior {
    /// Sends every message back.
    Echo,
    /// Sends `count` binary messages of `size` bytes, as fast as the peer reads.
    Flood { count: usize, size: usize },
    /// Answers the handshake with `302` to the server on this port.
    Redirect(u16),
    /// Sends a close frame with this code at once.
    CloseWith(u16),
    /// Drops the TCP connection right after the handshake, without a close frame.
    Drop,
    /// Chooses this sub-protocol whatever was offered.
    Choose(&'static str),
    /// Accepts the TCP connection and never answers the handshake.
    Silent,
    /// Completes the handshake and reads nothing more.
    Deaf,
    /// Sends a frame that breaks the protocol (reserved bits set) right after the handshake.
    Garbage,
    /// Sends `count` binary messages of 10 bytes and then drops the TCP connection.
    FloodThenDrop(usize),
    /// Completes the handshake, sends a close frame after this long, and reads nothing at all.
    LateCloseAndDeaf(Duration),
}

/// What the server saw.
#[derive(Default)]
pub(super) struct Seen {
    pub received: Mutex<Vec<Message>>,
    pub headers: Mutex<Vec<Vec<(String, String)>>>,
    /// How each connection ended: `Some(code)` for a close frame, `None` for a drop. With the
    /// time it was seen.
    pub ended: Mutex<Vec<(Option<u16>, Instant)>>,
    pub connections: AtomicUsize,
    pub sent: AtomicUsize,
    /// Pings the server received.
    pub pings: AtomicUsize,
}

pub(super) struct Server {
    pub port: u16,
    pub seen: Arc<Seen>,
}

impl Server {
    pub fn url(&self) -> String {
        format!("ws://127.0.0.1:{}/", self.port)
    }

    pub fn ended(&self) -> usize {
        self.seen.ended.lock().unwrap().len()
    }

    /// Waits until `count` connections ended; the close code of the last.
    pub fn wait_ended(&self, count: usize, within: Duration) -> Option<Option<u16>> {
        let until = Instant::now() + within;
        while Instant::now() < until {
            if self.ended() >= count {
                return self.seen.ended.lock().unwrap().last().map(|e| e.0);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    pub fn wait_connected(&self, count: usize, within: Duration) -> bool {
        let until = Instant::now() + within;
        while Instant::now() < until {
            if self.seen.connections.load(Ordering::SeqCst) >= count {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    pub fn start(behavior: Behavior) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Seen::default());
        let shared = Arc::clone(&seen);
        tauri::async_runtime::spawn(async move {
            let listener = TcpListener::from_std(listener).unwrap();
            while let Ok((tcp, _)) = listener.accept().await {
                shared.connections.fetch_add(1, Ordering::SeqCst);
                tauri::async_runtime::spawn(serve(tcp, behavior, Arc::clone(&shared)));
            }
        });
        Self { port, seen }
    }
}

// The handshake callback's `Err` is the library's `ErrorResponse`, a whole HTTP response.
#[allow(clippy::result_large_err)]
async fn serve(tcp: tokio::net::TcpStream, behavior: Behavior, seen: Arc<Seen>) {
    if let Behavior::Silent = behavior {
        let mut tcp = tcp;
        let mut buffer = [0u8; 1024];
        // Reads what the client sends and answers nothing, until it hangs up.
        while tokio::io::AsyncReadExt::read(&mut tcp, &mut buffer)
            .await
            .is_ok_and(|n| n > 0)
        {}
        seen.ended.lock().unwrap().push((None, Instant::now()));
        return;
    }
    let recorded = Arc::clone(&seen);
    let callback =
        move |request: &Request, mut response: Response| -> Result<Response, ErrorResponse> {
            recorded.headers.lock().unwrap().push(
                request
                    .headers()
                    .iter()
                    .map(|(n, v)| {
                        (
                            n.as_str().to_owned(),
                            v.to_str().unwrap_or_default().to_owned(),
                        )
                    })
                    .collect(),
            );
            match behavior {
                Behavior::Redirect(port) => {
                    Err(tokio_tungstenite::tungstenite::http::Response::builder()
                        .status(StatusCode::FOUND)
                        .header("Location", format!("ws://127.0.0.1:{port}/"))
                        .body(None)
                        .unwrap())
                }
                Behavior::Choose(protocol) => {
                    response
                        .headers_mut()
                        .insert("sec-websocket-protocol", protocol.parse().unwrap());
                    Ok(response)
                }
                _ => Ok(response),
            }
        };
    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tcp, callback).await else {
        return;
    };
    match behavior {
        Behavior::Drop => {
            drop(ws);
            seen.ended.lock().unwrap().push((None, Instant::now()));
            return;
        }
        Behavior::Deaf => {
            // Never reads: the client's writes back up once the buffers are full.
            tokio::time::sleep(Duration::from_secs(120)).await;
            return;
        }
        Behavior::Garbage => {
            use tokio::io::AsyncWriteExt;
            let _ = ws.get_mut().write_all(&[0xF1, 0x00]).await;
            let _ = ws.get_mut().flush().await;
        }
        Behavior::FloodThenDrop(count) => {
            for _ in 0..count {
                if ws.send(Message::binary(vec![7u8; 10])).await.is_err() {
                    break;
                }
                seen.sent.fetch_add(1, Ordering::SeqCst);
            }
            drop(ws);
            seen.ended.lock().unwrap().push((None, Instant::now()));
            return;
        }
        Behavior::LateCloseAndDeaf(after) => {
            tokio::time::sleep(after).await;
            let frame = CloseFrame {
                code: CloseCode::Normal,
                reason: "late".into(),
            };
            let _ = ws.send(Message::Close(Some(frame))).await;
            tokio::time::sleep(Duration::from_secs(120)).await;
            return;
        }
        Behavior::CloseWith(code) => {
            let frame = CloseFrame {
                code: CloseCode::from(code),
                reason: "bye".into(),
            };
            let _ = ws.send(Message::Close(Some(frame))).await;
        }
        Behavior::Flood { count, size } => {
            for i in 0..count {
                if ws
                    .send(Message::binary(vec![(i % 251) as u8; size]))
                    .await
                    .is_err()
                {
                    break;
                }
                seen.sent.fetch_add(1, Ordering::SeqCst);
            }
        }
        _ => {}
    }
    let mut closed: Option<u16> = None;
    while let Some(next) = ws.next().await {
        match next {
            Ok(Message::Close(frame)) => {
                closed = Some(frame.map_or(1005, |f| u16::from(f.code)));
                break;
            }
            Ok(message @ (Message::Text(_) | Message::Binary(_))) => {
                seen.received.lock().unwrap().push(message.clone());
                if matches!(behavior, Behavior::Echo) && ws.send(message).await.is_err() {
                    break;
                }
            }
            Ok(Message::Ping(_)) => {
                seen.pings.fetch_add(1, Ordering::SeqCst);
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    // The library queued its answer to a close frame; this puts it on the wire before the
    // connection is dropped, as a real server's does.
    let _ = tokio::time::timeout(Duration::from_secs(2), ws.flush()).await;
    seen.ended.lock().unwrap().push((closed, Instant::now()));
}
