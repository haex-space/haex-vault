//! The suite `media`: the media server on this device's loopback (spec 044 FR-012, spec 111 R6).
//!
//! Every check starts its own server, registers a file held in memory and asks it over a plain TCP
//! connection, so what is checked is the operating system's loopback and the server's own HTTP: the
//! whole file, ranges (middle, open end, suffix), an unsatisfiable range, an unknown token, a
//! released token and a token under the wrong scope. The window's part (a video that plays and
//! seeks) is a step of the window checks (T028).

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_util::sync::CancellationToken;

use crate::files::media::MediaServer;
use crate::files::streaming::BytesSource;
use crate::selftest::suite::{Check, CheckFuture, Outcome, Progress, Suite};

/// The size of the file the checks ask for: more than one chunk of any buffer on the way.
const SIZE: usize = 300_000;
const CONTENT_TYPE: &str = "video/mp4";
/// How long one request may take before the check says the server did not answer.
const REQUEST_LIMIT: Duration = Duration::from_secs(10);

/// What the server answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

fn content() -> Vec<u8> {
    (0..SIZE)
        .map(|i| u8::try_from(i * 31 % 251).unwrap_or(0))
        .collect()
}

/// A server with one file and the token of it. The server stops when this is dropped.
struct Fixture {
    server: MediaServer,
    token: String,
    bytes: Vec<u8>,
    stop: CancellationToken,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

async fn fixture(scope: Option<&str>) -> Result<Fixture, String> {
    let stop = CancellationToken::new();
    let server = MediaServer::start(stop.clone())
        .await
        .map_err(|error| format!("the server did not start on the loopback: {error}"))?;
    let bytes = content();
    let source = Arc::new(BytesSource::new(Arc::from(bytes.as_slice()), CONTENT_TYPE));
    let url = match scope {
        Some(scope) => server.register_scoped("selftest", scope, std::path::PathBuf::new(), source),
        None => server.register("selftest", source),
    };
    let token = url.rsplit('/').next().unwrap_or_default().to_owned();
    Ok(Fixture {
        server,
        token,
        bytes,
        stop,
    })
}

async fn get(fixture: &Fixture, path: &str, range: Option<&str>) -> Result<Answer, String> {
    let range = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
    let raw = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n{range}\r\n");
    let port = fixture.server.port();
    let exchange = async {
        let mut stream = TcpStream::connect(("127.0.0.1", port))
            .await
            .map_err(|error| format!("could not connect to the server: {error}"))?;
        stream
            .write_all(raw.as_bytes())
            .await
            .map_err(|error| format!("could not send the request: {error}"))?;
        let mut bytes = Vec::new();
        stream
            .read_to_end(&mut bytes)
            .await
            .map_err(|error| format!("could not read the answer: {error}"))?;
        Ok::<_, String>(bytes)
    };
    let bytes = tokio::time::timeout(REQUEST_LIMIT, exchange)
        .await
        .map_err(|_| format!("no answer within {} s", REQUEST_LIMIT.as_secs()))??;
    parse(&bytes)
}

fn parse(bytes: &[u8]) -> Result<Answer, String> {
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or("the answer has no end of headers")?
        + 4;
    let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| format!("the answer has no status: {head:?}"))?;
    Ok(Answer {
        status,
        head,
        body: bytes[split..].to_vec(),
    })
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

/// Fails with what was asked and seen unless the answer has status `want`.
pub fn expect_status(answer: &Answer, want: u16) -> Result<(), String> {
    if answer.status == want {
        return Ok(());
    }
    Err(format!("expected status {want}, saw {}", answer.status))
}

/// Fails unless `answer` is a `206` for the bytes `start..=end` of `content`: the header names the
/// span and the total, and the body is those bytes.
pub fn expect_range(
    answer: &Answer,
    content: &[u8],
    start: usize,
    end: usize,
) -> Result<(), String> {
    expect_status(answer, 206)?;
    let want = format!("bytes {start}-{end}/{}", content.len());
    match header(&answer.head, "content-range") {
        Some(seen) if seen == want => {}
        Some(seen) => return Err(format!("expected Content-Range {want}, saw {seen}")),
        None => return Err(format!("expected Content-Range {want}, saw none")),
    }
    if answer.body != content[start..=end] {
        return Err(format!(
            "the {} bytes of the body are not bytes {start}-{end} of the file",
            answer.body.len()
        ));
    }
    Ok(())
}

fn check_of<F, Fut>(id: &'static str, name: &'static str, tried: &'static str, body: F) -> Check
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), String>> + Send + 'static,
{
    Check {
        id,
        name,
        depends_on: &[],
        deadline: Duration::from_secs(30),
        run: Box::new(move |progress: Progress| -> CheckFuture {
            progress.step(tried);
            let next = body();
            Box::pin(async move {
                match next.await {
                    Ok(()) => Outcome::Passed,
                    Err(seen) => Outcome::Failed {
                        tried: tried.to_owned(),
                        seen,
                    },
                }
            })
        }),
    }
}

async fn whole() -> Result<(), String> {
    let f = fixture(None).await?;
    let answer = get(&f, &format!("/{}", f.token), None).await?;
    expect_status(&answer, 200)?;
    match header(&answer.head, "content-type") {
        Some(seen) if seen.eq_ignore_ascii_case(CONTENT_TYPE) => {}
        other => {
            return Err(format!(
                "expected Content-Type {CONTENT_TYPE}, saw {other:?}"
            ))
        }
    }
    if answer.body != f.bytes {
        return Err(format!(
            "the body has {} bytes and differs from the {SIZE} bytes of the file",
            answer.body.len()
        ));
    }
    Ok(())
}

async fn range() -> Result<(), String> {
    let f = fixture(None).await?;
    let path = format!("/{}", f.token);
    let middle = get(&f, &path, Some("bytes=1000-1999")).await?;
    expect_range(&middle, &f.bytes, 1000, 1999)?;
    let open = get(&f, &path, Some(&format!("bytes={}-", SIZE - 10))).await?;
    expect_range(&open, &f.bytes, SIZE - 10, SIZE - 1)?;
    let suffix = get(&f, &path, Some("bytes=-100")).await?;
    expect_range(&suffix, &f.bytes, SIZE - 100, SIZE - 1)
}

async fn unsatisfiable() -> Result<(), String> {
    let f = fixture(None).await?;
    let answer = get(
        &f,
        &format!("/{}", f.token),
        Some(&format!("bytes={}-", SIZE + 10)),
    )
    .await?;
    expect_status(&answer, 416)?;
    let want = format!("bytes */{SIZE}");
    match header(&answer.head, "content-range") {
        Some(seen) if seen == want => Ok(()),
        other => Err(format!("expected Content-Range {want}, saw {other:?}")),
    }
}

async fn unknown_token() -> Result<(), String> {
    let f = fixture(None).await?;
    let answer = get(&f, "/00000000-0000-0000-0000-000000000000", None).await?;
    expect_status(&answer, 404)
}

async fn released_token() -> Result<(), String> {
    let f = fixture(None).await?;
    let url = f.server.url_of(&f.token);
    expect_status(&get(&f, &format!("/{}", f.token), None).await?, 200)?;
    if !f.server.release(&url) {
        return Err("the server did not know the token it had just given".to_owned());
    }
    expect_status(&get(&f, &format!("/{}", f.token), None).await?, 404)
}

async fn scope() -> Result<(), String> {
    let f = fixture(Some("ext-1")).await?;
    expect_status(&get(&f, &format!("/ext-1/{}", f.token), None).await?, 200)?;
    expect_status(&get(&f, &format!("/{}", f.token), None).await?, 404)?;
    expect_status(&get(&f, &format!("/ext-2/{}", f.token), None).await?, 404)
}

pub fn suite() -> Suite {
    Suite {
        id: "media",
        checks: vec![
            check_of(
                "media.whole_file",
                "Whole file with its type",
                "asked the media server for a whole file",
                whole,
            ),
            check_of(
                "media.range",
                "Ranges: middle, open end, suffix",
                "asked for byte ranges of a file",
                range,
            ),
            check_of(
                "media.unsatisfiable",
                "A range past the end",
                "asked for a range past the end of the file",
                unsatisfiable,
            ),
            check_of(
                "media.unknown_token",
                "An unknown token",
                "asked for a token the server never gave",
                unknown_token,
            ),
            check_of(
                "media.released_token",
                "A released token",
                "released a token and asked for it again",
                released_token,
            ),
            check_of(
                "media.scope",
                "A token under the wrong scope",
                "asked for a scoped token without and under another scope",
                scope,
            ),
        ],
    }
}
