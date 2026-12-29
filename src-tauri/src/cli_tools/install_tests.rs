//! Installing a tool: the happy path, and every way an attempt can end without touching what is
//! installed (spec 094, T015, FR-005 to FR-007, FR-022, SC-005). The programs are small shell
//! scripts served by a local server, so these run on Unix only.
#![cfg(unix)]

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flate2::write::GzEncoder;
use flate2::Compression;
use tar::{Builder, EntryType, Header};
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{install, lock, InstallContext, InstallError, Phase, Progress, DOWNLOAD_FILE};
use crate::cli_tools::catalog::{Artifact, ArtifactKind, Catalog};
use crate::cli_tools::containment::EnvContainment;
use crate::cli_tools::installed::{InstallMarker, MARKER_FILE};
use crate::cli_tools::platform::PlatformKey;
use crate::cli_tools::record::Record;
use crate::models::hash::sha256_bytes_hex;

#[path = "install_abacus_tests.rs"]
mod abacus;
#[path = "install_cancellation_and_refusals_tests.rs"]
mod cancellation_and_refusals;
#[path = "install_download_tests.rs"]
mod download;
#[path = "install_result_checks_tests.rs"]
mod result_checks;
#[path = "install_updates_tests.rs"]
mod updates;
#[path = "install_zip_packages_tests.rs"]
mod zip_packages;

const PLATFORM: PlatformKey = PlatformKey::LinuxX64;
const VERSION: &str = "1.0.0";

fn script(body: &str) -> Vec<u8> {
    format!("#!/bin/sh\n{body}\n").into_bytes()
}

fn reports(version: &str) -> Vec<u8> {
    script(&format!("echo \"tool {version}\""))
}

fn artifact(url: &str, body: &[u8], kind: ArtifactKind, unpacked: Option<u64>) -> Artifact {
    Artifact {
        url: url.to_string(),
        sha256: sha256_bytes_hex(body),
        size: body.len() as u64,
        kind,
        unpacked_size: unpacked,
        requires_avx2: false,
        proof: None,
    }
}

struct Fixture {
    dir: TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: TempDir::new().unwrap(),
        }
    }

    fn vendor_dir(&self, vendor: &str) -> std::path::PathBuf {
        self.dir.path().join("cli-tools").join(vendor)
    }

    fn context(&self, vendor: &str, artifact: Artifact) -> InstallContext {
        let definition = Catalog::shipped().vendor(vendor).unwrap().clone();
        InstallContext {
            vendor: Arc::new(definition),
            version: VERSION.to_string(),
            artifact,
            platform: PLATFORM,
            vendor_dir: self.vendor_dir(vendor),
            home: self.dir.path().join("home"),
            run_root: self.dir.path().join("home").join("run"),
            containment: Arc::new(EnvContainment),
            record: Record::new(self.dir.path().join("home").join("records")),
        }
    }

    /// Entries of the vendor folder other than the lock file.
    fn entries(&self, vendor: &str) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.vendor_dir(vendor))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|name| name != ".install.lock")
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

async fn serve(body: Vec<u8>) -> (MockServer, String) {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/tool"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
        .mount(&server)
        .await;
    let url = format!("{}/tool", server.uri());
    (server, url)
}

async fn run(
    ctx: &InstallContext,
) -> Result<crate::cli_tools::installed::Installation, InstallError> {
    install(ctx, &CancellationToken::new(), |_| {}).await
}

fn tar_gz(build: impl FnOnce(&mut Builder<GzEncoder<Vec<u8>>>)) -> Vec<u8> {
    let mut builder = Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    build(&mut builder);
    builder.into_inner().unwrap().finish().unwrap()
}

fn add(builder: &mut Builder<GzEncoder<Vec<u8>>>, name: &str, mode: u32, data: &[u8]) {
    let mut header = Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(mode);
    header.set_cksum();
    builder.append_data(&mut header, name, data).unwrap();
}

/// A server that promises more bytes than it sends and closes the connection.
async fn cut_off_server(promised: usize, sent: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {promised}\r\nconnection: close\r\n\r\n"
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(&vec![b'x'; sent]).await;
            let _ = socket.shutdown().await;
        }
    });
    format!("http://{address}/tool")
}

/// Installs `version` of Claude, a program that reports it, into the fixture's vault.
async fn put_version(
    fixture: &Fixture,
    version: &str,
) -> crate::cli_tools::installed::Installation {
    let body = reports(version);
    let (_server, url) = serve(body.clone()).await;
    let mut ctx = fixture.context("claude", artifact(&url, &body, ArtifactKind::File, None));
    ctx.version = version.to_string();
    run(&ctx).await.unwrap()
}

fn lease_of(fixture: &Fixture, version: &str) -> crate::cli_tools::uses::Lease {
    crate::cli_tools::uses::Lease::take(
        fixture.vendor_dir("claude"),
        version.to_string(),
        Arc::new(Catalog::shipped().vendor("claude").unwrap().clone()),
        Some(PLATFORM),
        None,
    )
}

// A zip package, as the Windows builds of a vendor come (spec 096).

fn zipped(build: impl FnOnce(&mut zip::ZipWriter<std::io::Cursor<Vec<u8>>>)) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    build(&mut writer);
    writer.finish().unwrap().into_inner()
}

fn add_zipped(
    writer: &mut zip::ZipWriter<std::io::Cursor<Vec<u8>>>,
    name: &str,
    mode: u32,
    data: &[u8],
) {
    use std::io::Write;
    let options = zip::write::SimpleFileOptions::default().unix_permissions(mode);
    writer.start_file(name, options).unwrap();
    writer.write_all(data).unwrap();
}

// ---- Abacus AI (spec 096 US5, T039) ----

/// What `abacusai --version` prints.
fn abacus_says(version: &str) -> Vec<u8> {
    script(&format!("echo \"Abacus.AI CLI version {version}\""))
}

/// A release archive as the vendor ships it: the program and a Sigstore bundle next to it.
fn abacus_release(program: &[u8]) -> Vec<u8> {
    tar_gz(|b| {
        add(b, "abacusai", 0o755, program);
        add(
            b,
            "abacusai-linux-x64.sigstore",
            0o644,
            b"{\"bundle\":true}",
        );
    })
}

// ---- Abacus AI on Windows: the zip build (spec 096 US5, T041) ----

/// The zip of the Windows build, with its program and the Sigstore file the release carries.
fn abacus_windows_release(program: &[u8]) -> Vec<u8> {
    zipped(|w| {
        add_zipped(w, "abacusai.exe", 0o755, program);
        add_zipped(
            w,
            "abacusai-win32-x64.sigstore",
            0o644,
            b"{\"bundle\":true}",
        );
    })
}
