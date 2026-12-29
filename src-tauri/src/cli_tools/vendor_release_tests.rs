//! The check and the signed manifest (spec 122, T005, T007). The fixtures under
//! `fixtures/release/` are signed with a throwaway test key; `program.sh` is the program they list.

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{check, last_answer, verified_artifact};
use crate::cli_tools::catalog::{Catalog, VendorDefinition};
use crate::cli_tools::install::InstallError;
use crate::cli_tools::platform::PlatformKey;
use crate::cli_tools::update_source::Verifier;

const KEY: &str = include_str!("fixtures/release/key.asc");
const FINGERPRINT: &str = include_str!("fixtures/release/key.fpr");
const MANIFEST: &str = include_str!("fixtures/release/manifest.json");
const SIGNATURE: &str = include_str!("fixtures/release/manifest.json.sig");

/// The shipped claude definition with its addresses on `server` and the test key.
fn vendor(server: &MockServer) -> VendorDefinition {
    let mut vendor = Catalog::shipped().vendor("claude").unwrap().clone();
    let updates = vendor.updates.as_mut().unwrap();
    let base = server.uri();
    updates.latest_url = format!("{base}/latest");
    updates.download_url = format!("{base}/{{version}}/{{platform}}/{{executable}}");
    updates.verifier = Verifier::OpenpgpManifest {
        manifest_url: format!("{base}/{{version}}/manifest.json"),
        release_key: KEY.to_string(),
        release_key_fingerprint: FINGERPRINT.to_string(),
    };
    vendor
}

async fn serve(server: &MockServer, at: &str, body: &str) {
    Mock::given(method("GET"))
        .and(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(server)
        .await;
}

async fn release(version: &str, manifest: &str) -> MockServer {
    let server = MockServer::start().await;
    serve(&server, &format!("/{version}/manifest.json"), manifest).await;
    serve(&server, &format!("/{version}/manifest.json.sig"), SIGNATURE).await;
    server
}

#[tokio::test]
async fn a_signed_manifest_gives_the_program_of_the_device() {
    let server = release("9.9.9", MANIFEST).await;
    let (key, artifact) = verified_artifact(&vendor(&server), "9.9.9", PlatformKey::LinuxX64, true)
        .await
        .unwrap();
    assert_eq!(key, PlatformKey::LinuxX64);
    assert_eq!(
        artifact.url,
        format!("{}/9.9.9/linux-x64/claude", server.uri())
    );
    assert_eq!(artifact.sha256.len(), 64);
    assert!(artifact.size > 0);
}

#[tokio::test]
async fn a_changed_manifest_another_key_and_another_version_are_refused() {
    let changed = MANIFEST.replace("\"size\":", "\"size\": ");
    let server = release("9.9.9", &changed).await;
    assert_eq!(
        verified_artifact(&vendor(&server), "9.9.9", PlatformKey::LinuxX64, true).await,
        Err(InstallError::SignatureInvalid)
    );

    let server = release("9.9.9", MANIFEST).await;
    let mut pinned = vendor(&server);
    let shipped = Catalog::shipped().vendor("claude").unwrap().updates.clone();
    let shipped = shipped.unwrap();
    let updates = pinned.updates.as_mut().unwrap();
    let Verifier::OpenpgpManifest {
        release_key: key,
        release_key_fingerprint: fingerprint,
        ..
    } = shipped.verifier
    else {
        panic!("claude is checked by a signed manifest");
    };
    let Verifier::OpenpgpManifest {
        release_key,
        release_key_fingerprint,
        ..
    } = &mut updates.verifier
    else {
        panic!("claude is checked by a signed manifest");
    };
    *release_key = key;
    *release_key_fingerprint = fingerprint;
    assert_eq!(
        verified_artifact(&pinned, "9.9.9", PlatformKey::LinuxX64, true).await,
        Err(InstallError::SignatureInvalid)
    );

    // A signed manifest of another release served under the asked version.
    let server = release("8.8.8", MANIFEST).await;
    assert_eq!(
        verified_artifact(&vendor(&server), "8.8.8", PlatformKey::LinuxX64, true).await,
        Err(InstallError::SignatureInvalid)
    );
}

#[tokio::test]
async fn a_device_the_release_has_no_program_for_gets_none() {
    let server = release("9.9.9", MANIFEST).await;
    assert_eq!(
        verified_artifact(&vendor(&server), "9.9.9", PlatformKey::DarwinArm64, true).await,
        Err(InstallError::UnsupportedPlatform)
    );
}

#[tokio::test]
async fn one_request_answers_for_an_hour_and_carries_a_generic_name() {
    let server = MockServer::start().await;
    serve(&server, "/latest", "9.9.9\n").await;
    let dir = tempfile::TempDir::new().unwrap();
    let vendor = vendor(&server);

    let first = check(&vendor, dir.path(), false).await.unwrap().unwrap();
    assert_eq!(first.version, "9.9.9");
    assert_eq!(check(&vendor, dir.path(), false).await, Ok(Some(first)));
    assert_eq!(server.received_requests().await.unwrap().len(), 1);

    check(&vendor, dir.path(), true).await.unwrap();
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].headers["user-agent"], "haex");
    assert_eq!(requests[0].url.query(), None);
}

#[tokio::test]
async fn an_answer_that_is_no_release_version_keeps_the_earlier_one() {
    let server = MockServer::start().await;
    let dir = tempfile::TempDir::new().unwrap();
    let vendor = vendor(&server);
    serve(&server, "/latest", "9.9.9").await;
    check(&vendor, dir.path(), true).await.unwrap();

    for bad in ["10.0.0-beta.1", "<html>", "10.0.0 and more"] {
        server.reset().await;
        serve(&server, "/latest", bad).await;
        assert_eq!(
            check(&vendor, dir.path(), true).await,
            Err(InstallError::BadAnswer),
            "{bad}"
        );
    }
    assert_eq!(last_answer(dir.path()).unwrap().version, "9.9.9");
}

#[tokio::test]
async fn a_redirect_to_another_host_is_not_followed() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/latest"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", "https://example.com/latest"),
        )
        .mount(&server)
        .await;
    let dir = tempfile::TempDir::new().unwrap();
    assert_eq!(
        check(&vendor(&server), dir.path(), true).await,
        Err(InstallError::ServerError {
            status: "302".to_string()
        })
    );
}

#[tokio::test]
async fn a_download_is_not_redirected_to_another_host() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/program"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", "https://example.com/program"),
        )
        .mount(&server)
        .await;
    let dir = tempfile::TempDir::new().unwrap();
    let client = super::client(&vendor(&server)).unwrap();
    let address = format!("{}/program", server.uri());
    let got = crate::models::download::download_with(
        client,
        &address,
        dir.path().join("program"),
        |_| {},
    )
    .await;
    assert!(got.is_err_and(|error| error.to_string().contains("302")));
}
