use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use wiremock::ResponseTemplate;

use super::*;
use crate::marketplace::test_support::{entry, TestMarketplace};

#[path = "download_limits_and_cancelling_tests.rs"]
mod limits_and_cancelling;
#[path = "download_stream_collection_tests.rs"]
mod stream_collection;
#[path = "download_verification_tests.rs"]
mod verification;

const SLUG: &str = "tetris";
const VERSION: &str = "1.0.0";

fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn reason(error: HaexError) -> String {
    match error {
        HaexError::Marketplace { reason } => reason,
        other => panic!("not a marketplace error: {other:?}"),
    }
}

fn limits(size: u64, hash: &str) -> Limits {
    Limits {
        max: ARCHIVE_BYTES,
        size,
        hash: hash.to_owned(),
    }
}

/// A version as the details list it, with the checksum and size of `bytes` unless overridden.
fn listed(bytes: &[u8], min_app: Option<&str>) -> Value {
    json!({
        "version": VERSION,
        "bundleSize": bytes.len(),
        "bundleHash": sha256(bytes),
        "minAppVersion": min_app,
        "maxAppVersion": null,
    })
}

/// A marketplace and a second server for the files, as with a signed address on another host.
struct Fixture {
    market: TestMarketplace,
    files: TestMarketplace,
}

impl Fixture {
    async fn new(listed: Value, answer: Value) -> Self {
        let market = TestMarketplace::start().await;
        let files = TestMarketplace::start().await;
        market
            .json(
                &format!("/extensions/{SLUG}"),
                200,
                entry(SLUG, 1, vec![listed]),
            )
            .await;
        let mut answer = answer;
        answer["downloadUrl"] = json!(format!("{}/bundle.xt", files.origin()));
        market
            .json(&format!("/extensions/{SLUG}/download"), 200, answer)
            .await;
        Self { market, files }
    }

    /// Serves `served` while the marketplace promises `promised`.
    async fn serving(served: &[u8], promised: &[u8]) -> Self {
        let fixture = Self::new(listed(promised, None), answer_for(promised)).await;
        fixture
            .files
            .reply(
                "/bundle.xt",
                ResponseTemplate::new(200).set_body_bytes(served.to_vec()),
            )
            .await;
        fixture
    }

    fn source(&self) -> Source {
        Source {
            id: "market".into(),
            name: "Market".into(),
            base_url: self.market.base_url(),
            auth: None,
            unavailable: None,
        }
    }

    async fn download(&self) -> (Result<Vec<u8>>, Vec<DownloadProgress>) {
        let mut seen = Vec::new();
        let result = download_bundle(
            Http::default(),
            &self.source(),
            SLUG,
            VERSION,
            &app_version(),
            &CancellationToken::new(),
            &mut |progress| seen.push(progress),
        )
        .await;
        (result, seen)
    }
}

fn answer_for(bytes: &[u8]) -> Value {
    json!({ "version": VERSION, "bundleSize": bytes.len(), "bundleHash": sha256(bytes) })
}

/// A server that sends `total` bytes as fast as the client takes them and counts what it wrote.
async fn flood(total: u64) -> (String, Arc<AtomicU64>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let written = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&written);
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        let mut buffer = [0u8; 4096];
        while !head.ends_with(b"\r\n\r\n") {
            match socket.read(&mut buffer).await {
                Ok(0) | Err(_) => return,
                Ok(n) => head.extend_from_slice(&buffer[..n]),
            }
        }
        let header =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n");
        if socket.write_all(header.as_bytes()).await.is_err() {
            return;
        }
        let chunk = vec![0u8; 64 * 1024];
        while counter.load(Ordering::SeqCst) < total {
            if socket.write_all(&chunk).await.is_err() {
                break;
            }
            counter.fetch_add(chunk.len() as u64, Ordering::SeqCst);
        }
    });
    (origin, written, task)
}

fn wire(size: Option<u64>, hash: Option<&str>, version: &str, url: &str) -> WireDownload {
    WireDownload {
        download_url: url.into(),
        version: version.into(),
        bundle_size: size,
        bundle_hash: hash.map(str::to_owned),
    }
}

fn chunks(parts: Vec<Vec<u8>>) -> impl Stream<Item = std::result::Result<Vec<u8>, std::io::Error>> {
    futures::stream::iter(parts.into_iter().map(Ok))
}
