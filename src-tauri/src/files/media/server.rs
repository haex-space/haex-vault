//! The local media server (spec 044 FR-012, FR-013, FR-016, research R4, contracts/media-server.md;
//! after haex-vault 2.x (Legacy) `src-tauri/src/media_server/mod.rs`, revision
//! fc4e84b61a050576ba42e0dc832d04064a8605a3).
//!
//! WebKitGTK plays `<video>`/`<audio>` only from http(s), and `asset://` has no ranges, so haex-vault
//! serves opened files on `127.0.0.1` at a random port. Every file gets an unguessable token for one
//! tab; any other path, also `/`, is `404`. A token ends with [`MediaServer::release`], with
//! [`MediaServer::release_tab`] when its tab closes, and with the process when the vault locks
//! (ADR 0003): the accept loop stops with the gate's token. Bodies go out through a fixed buffer of
//! [`CHUNK`] bytes, whatever the size of the file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::http::{self, Head, MAX_HEAD};
use super::range::{span, Span};
use crate::files::streaming::StreamingSource;

/// The most of a body held in memory at once.
pub const CHUNK: usize = 256 * 1024;

struct Grant {
    tab: String,
    /// The part of the address in front of the token, if the token is served only under it: the
    /// id of the extension that owns an extension's stream (spec 109). `None` for the host's own.
    scope: Option<String>,
    /// The file on this device, for a local source; `None` otherwise.
    root: Option<PathBuf>,
    source: Arc<dyn StreamingSource>,
    /// Cancels a response that already cloned this grant when its address is released.
    cancel: CancellationToken,
}

type Grants = Arc<Mutex<HashMap<String, Grant>>>;

/// The running server; cheap to clone.
#[derive(Clone)]
pub struct MediaServer {
    port: u16,
    grants: Grants,
}

impl MediaServer {
    /// Binds `127.0.0.1` on a random port and serves until `stop` is cancelled.
    pub async fn start(stop: CancellationToken) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let grants: Grants = Arc::default();
        let served = Arc::clone(&grants);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = stop.cancelled() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { continue };
                        let grants = Arc::clone(&served);
                        tokio::spawn(async move {
                            if let Err(error) = serve(stream, grants).await {
                                log::debug!("files: a media request ended early: {error}");
                            }
                        });
                    }
                }
            }
        });
        Ok(Self { port, grants })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    fn grants(&self) -> MutexGuard<'_, HashMap<String, Grant>> {
        self.grants.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The origin of the server: scheme, host and port, without a trailing `/`. The policy of an
    /// extension frame names exactly this to let the frame read its streams (spec 109 FR-009).
    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The URL of `token`.
    pub fn url_of(&self, token: &str) -> String {
        format!("{}/{token}", self.origin())
    }

    /// The URL of `token` under `scope`: the one such a token is served under.
    pub fn scoped_url_of(&self, scope: &str, token: &str) -> String {
        format!("{}/{scope}/{token}", self.origin())
    }

    /// Serves `source` for `tab` under a new token; returns its URL.
    pub fn register(&self, tab: &str, source: Arc<dyn StreamingSource>) -> String {
        self.grant(tab, None, None, source)
    }

    /// Like [`Self::register`] for a source that reads the file `root` of this device, so
    /// [`Self::release_under`] finds it.
    pub fn register_file(
        &self,
        tab: &str,
        root: PathBuf,
        source: Arc<dyn StreamingSource>,
    ) -> String {
        self.grant(tab, None, Some(root), source)
    }

    /// Like [`Self::register_file`], served only under `scope`: `<origin>/<scope>/<token>`, and
    /// nowhere else, so what knows the token but not the scope gets `404` (spec 109: the scope is
    /// the id of the extension whose frame `tab` is).
    pub fn register_scoped(
        &self,
        tab: &str,
        scope: &str,
        root: PathBuf,
        source: Arc<dyn StreamingSource>,
    ) -> String {
        self.grant(tab, Some(scope), Some(root), source)
    }

    fn grant(
        &self,
        tab: &str,
        scope: Option<&str>,
        root: Option<PathBuf>,
        source: Arc<dyn StreamingSource>,
    ) -> String {
        let token = Uuid::new_v4().to_string();
        self.grants().insert(
            token.clone(),
            Grant {
                tab: tab.to_owned(),
                scope: scope.map(str::to_owned),
                root,
                source,
                cancel: CancellationToken::new(),
            },
        );
        match scope {
            Some(scope) => self.scoped_url_of(scope, &token),
            None => self.url_of(&token),
        }
    }

    /// How many tokens `tab` holds.
    pub fn count_tab(&self, tab: &str) -> usize {
        self.grants()
            .values()
            .filter(|grant| grant.tab == tab)
            .count()
    }

    /// Ends the token of `url` (or a bare token); true when there was one.
    pub fn release(&self, url: &str) -> bool {
        let token = url.rsplit('/').next().unwrap_or(url);
        let grant = self.grants().remove(token);
        if let Some(grant) = grant {
            grant.cancel.cancel();
            true
        } else {
            false
        }
    }

    /// Ends every token of `tab`.
    pub fn release_tab(&self, tab: &str) {
        self.grants().retain(|_, grant| {
            let keep = grant.tab != tab;
            if !keep {
                grant.cancel.cancel();
            }
            keep
        });
    }

    /// Ends the tokens of files at or below `prefix`, before a drive is released (spec 064
    /// research R9); returns how many ended.
    pub fn release_under(&self, prefix: &Path) -> usize {
        let mut grants = self.grants();
        let before = grants.len();
        grants.retain(|_, grant| {
            let keep = !grant
                .root
                .as_ref()
                .is_some_and(|root| root.starts_with(prefix));
            if !keep {
                grant.cancel.cancel();
            }
            keep
        });
        before - grants.len()
    }
}

async fn serve(mut stream: TcpStream, grants: Grants) -> std::io::Result<()> {
    let Some(head) = read_head(&mut stream).await? else {
        return write(&mut stream, &http::empty(400, "Bad Request")).await;
    };
    log::debug!(
        "files: media {} {} range {:?}",
        head.method,
        head.path.get(..9).unwrap_or(&head.path),
        head.range
    );
    if head.method == "OPTIONS" {
        return write(&mut stream, &http::empty(204, "No Content")).await;
    }
    if head.method != "GET" && head.method != "HEAD" {
        return write(&mut stream, &http::empty(405, "Method Not Allowed")).await;
    }
    let grant = http::route_of(&head.path).and_then(|(scope, token)| {
        grants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(token)
            .filter(|grant| grant.scope.as_deref() == scope)
            .map(|grant| (Arc::clone(&grant.source), grant.cancel.clone()))
    });
    let Some((source, cancel)) = grant else {
        return write(&mut stream, &http::empty(404, "Not Found")).await;
    };
    let total = tokio::select! {
        () = cancel.cancelled() => return Ok(()),
        result = source.size() => match result {
            Ok(total) => total,
            Err(_) => return write(&mut stream, &http::empty(404, "Not Found")).await,
        },
    };
    let (start, length, part) = match span(head.range.as_deref(), total) {
        Span::Whole => (0, total, None),
        Span::Part { start, end } => (start, end - start + 1, Some((start, end, total))),
        Span::Unsatisfiable => return write(&mut stream, &http::unsatisfiable(total)).await,
    };
    let response_head = http::body(source.content_type(), length, part);
    tokio::select! {
        () = cancel.cancelled() => return Ok(()),
        result = stream.write_all(response_head.as_bytes()) => result?,
    }
    if head.method == "HEAD" || length == 0 {
        return stream.shutdown().await;
    }
    let mut reader = tokio::select! {
        () = cancel.cancelled() => return Ok(()),
        result = source.open_range(start, length) => result?,
    };
    copy_body_until(&mut reader, &mut stream, &cancel).await?;
    stream.shutdown().await
}

/// Reads the request head; `None` when it is broken or larger than [`MAX_HEAD`].
async fn read_head(stream: &mut TcpStream) -> std::io::Result<Option<Head>> {
    let mut bytes = Vec::with_capacity(1024);
    let mut buf = [0u8; 4096];
    loop {
        if let Some(head) = http::parse_head(&bytes) {
            return Ok(Some(head));
        }
        if bytes.len() > MAX_HEAD {
            return Ok(None);
        }
        let read = stream.read(&mut buf).await?;
        if read == 0 {
            return Ok(None);
        }
        bytes.extend_from_slice(&buf[..read]);
    }
}

/// Answers with a head alone and closes.
async fn write(stream: &mut TcpStream, head: &str) -> std::io::Result<()> {
    stream.write_all(head.as_bytes()).await?;
    stream.shutdown().await
}

/// Copies `reader` to `writer` through one buffer of [`CHUNK`] bytes (FR-013).
pub async fn copy_body(
    reader: &mut (dyn AsyncRead + Send + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
) -> std::io::Result<()> {
    let mut buf = vec![0u8; CHUNK];
    loop {
        let read = reader.read(&mut buf).await?;
        if read == 0 {
            return writer.flush().await;
        }
        writer.write_all(&buf[..read]).await?;
    }
}

/// Copies a response body until the grant is released, so a response already in flight ends with
/// its frame, revoked permission, or released drive.
async fn copy_body_until(
    reader: &mut (dyn AsyncRead + Send + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
    cancel: &CancellationToken,
) -> std::io::Result<()> {
    let mut buf = vec![0u8; CHUNK];
    loop {
        let read = tokio::select! {
            () = cancel.cancelled() => return Ok(()),
            result = reader.read(&mut buf) => result?,
        };
        if read == 0 {
            return writer.flush().await;
        }
        tokio::select! {
            () = cancel.cancelled() => return Ok(()),
            result = writer.write_all(&buf[..read]) => result?,
        }
    }
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
