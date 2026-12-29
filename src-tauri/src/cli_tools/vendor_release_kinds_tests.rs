//! The GitHub release and the Sigstore bundle (spec 122 stage 2, T021, T023). The bundle under
//! `fixtures/sigstore/` is Abacus AI's own for `abacusai` 2.10.29 on linux-x64, and
//! `program.sha256` is the hash of that program.

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{check, verified_artifact, verify_bundle};
use crate::cli_tools::catalog::{ArtifactKind, BundleProof, Catalog, VendorDefinition};
use crate::cli_tools::install::InstallError;
use crate::cli_tools::platform::PlatformKey;
use crate::cli_tools::update_source::Verifier;

const ASSET: &str = "codex-package-x86_64-unknown-linux-musl.tar.gz";
const SUM: &str = "2cb8bcc392ab72cb8bcc392ab72cb8bcc392ab72cb8bcc392ab72cb8bcc392ab";
const BUNDLE: &str = include_str!("fixtures/sigstore/abacusai-linux-x64.sigstore");
const PROGRAM: &str = include_str!("fixtures/sigstore/program.sha256");

/// The shipped codex definition with its addresses on `server`.
fn codex(server: &MockServer) -> VendorDefinition {
    let mut vendor = Catalog::shipped().vendor("codex").unwrap().clone();
    let updates = vendor.updates.as_mut().unwrap();
    let base = server.uri();
    updates.latest_url = format!("{base}/latest");
    updates.download_url = format!("{base}/{{version}}/{{asset}}");
    let Verifier::GithubRelease {
        release_url,
        checksums_url,
        ..
    } = &mut updates.verifier
    else {
        panic!("codex is checked against its GitHub release");
    };
    *release_url = format!("{base}/tags/{{version}}");
    *checksums_url = format!("{base}/{{version}}/SHA256SUMS");
    vendor
}

async fn serve(server: &MockServer, at: &str, body: String) {
    Mock::given(method("GET"))
        .and(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(server)
        .await;
}

async fn release(digest: &str, sum: &str) -> MockServer {
    let server = MockServer::start().await;
    let described = json!({
        "tag_name": "rust-v9.9.9",
        "assets": [{ "name": ASSET, "size": 123, "digest": format!("sha256:{digest}") }],
    });
    serve(&server, "/tags/9.9.9", described.to_string()).await;
    serve(&server, "/9.9.9/SHA256SUMS", format!("{sum}  {ASSET}\n")).await;
    server
}

#[tokio::test]
async fn a_github_release_whose_two_sums_agree_gives_the_archive() {
    let server = release(SUM, SUM).await;
    let (key, artifact) = verified_artifact(&codex(&server), "9.9.9", PlatformKey::LinuxX64, true)
        .await
        .unwrap();
    assert_eq!(key, PlatformKey::LinuxX64);
    assert_eq!(artifact.url, format!("{}/9.9.9/{ASSET}", server.uri()));
    assert_eq!((artifact.sha256.as_str(), artifact.size), (SUM, 123));
    assert_eq!(artifact.kind, ArtifactKind::TarGz);
    assert!(artifact.unpacked_size.is_some_and(|size| size > 123));
}

#[tokio::test]
async fn sums_that_disagree_and_an_unlisted_asset_are_refused() {
    let other = "0".repeat(64);
    let server = release(SUM, &other).await;
    assert_eq!(
        verified_artifact(&codex(&server), "9.9.9", PlatformKey::LinuxX64, true).await,
        Err(InstallError::IntegrityMismatch)
    );
    // The release holds no asset for this device.
    assert_eq!(
        verified_artifact(&codex(&server), "9.9.9", PlatformKey::DarwinArm64, true).await,
        Err(InstallError::UnsupportedPlatform)
    );
}

#[tokio::test]
async fn the_latest_release_names_the_newest_version() {
    let server = MockServer::start().await;
    serve(
        &server,
        "/latest",
        json!({ "tag_name": "rust-v9.9.9" }).to_string(),
    )
    .await;
    let dir = tempfile::TempDir::new().unwrap();
    let answer = check(&codex(&server), dir.path(), true).await.unwrap();
    assert_eq!(answer.unwrap().version, "9.9.9");
}

#[tokio::test]
async fn abacus_answers_its_newest_version_and_offers_the_archive_with_its_proof() {
    let server = MockServer::start().await;
    let mut vendor = Catalog::shipped().vendor("abacusai").unwrap().clone();
    vendor.updates.as_mut().unwrap().latest_url = format!("{}/latest", server.uri());
    serve(
        &server,
        "/latest",
        json!({ "success": true, "result": { "version": "2.10.29" } }).to_string(),
    )
    .await;
    let dir = tempfile::TempDir::new().unwrap();
    let answer = check(&vendor, dir.path(), true).await.unwrap();
    assert_eq!(answer.unwrap().version, "2.10.29");

    let (_, artifact) = verified_artifact(&vendor, "2.10.29", PlatformKey::LinuxX64, true)
        .await
        .unwrap();
    let proof = artifact.proof.expect("checked by its bundle");
    assert_eq!(proof.bundle, "abacusai-linux-x64.sigstore");
    assert!(proof.identity.ends_with("@refs/tags/cli-v2.10.29"));
}

fn proof(version: &str) -> BundleProof {
    let vendor = Catalog::shipped().vendor("abacusai").unwrap();
    let Verifier::SigstoreBundle {
        identity, issuer, ..
    } = &vendor.updates.as_ref().unwrap().verifier
    else {
        panic!("abacus is checked against a bundle");
    };
    BundleProof {
        bundle: "bundle.sigstore".to_string(),
        identity: identity.replace("{version}", version),
        issuer: issuer.clone(),
    }
}

#[test]
fn the_vendors_bundle_accepts_its_program_and_nothing_else() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("bundle.sigstore"), BUNDLE).unwrap();
    let digest = PROGRAM.trim();

    assert_eq!(verify_bundle(dir.path(), digest, &proof("2.10.29")), Ok(()));
    for (digest, version) in [(SUM, "2.10.29"), (digest, "2.10.28")] {
        assert_eq!(
            verify_bundle(dir.path(), digest, &proof(version)),
            Err(InstallError::SignatureInvalid),
            "{version}"
        );
    }
    std::fs::remove_file(dir.path().join("bundle.sigstore")).unwrap();
    assert_eq!(
        verify_bundle(dir.path(), digest, &proof("2.10.29")),
        Err(InstallError::SignatureInvalid)
    );
}
