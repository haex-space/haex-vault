//! The embedded test extension (spec 111 T049, research A4): it is what its sources build, it
//! verifies, and its manifest declares what the self-test calls.

use std::path::{Path, PathBuf};

use ed25519_dalek::SigningKey;
use haex_bundle::jcs::parse_restricted;
use haex_bundle::{build_archive, Entry};
use sha2::{Digest, Sha256};

use super::bundle::BUNDLE;
use super::extension_discovery::TOOL;
use crate::extensions::bundle::{verify_bundle, Manifest, ToolEffect};

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../extensions/selftest")
}

fn committed() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/selftest/bundle/selftest.xt")
}

/// The key of the test extension: from a public seed, so anyone can rebuild the bundle. It signs
/// this bundle only and must never be trusted elsewhere (ADR 0012).
fn test_key() -> SigningKey {
    let seed =
        Sha256::digest(b"haex spec 111 self-test extension only, never use for real signing");
    SigningKey::from_bytes(&seed.into())
}

fn build() -> Vec<u8> {
    let read = |name: &str| std::fs::read(source().join(name)).expect("selftest source");
    let manifest =
        parse_restricted(&String::from_utf8(read("manifest.json")).expect("manifest text"))
            .expect("manifest");
    let files = ["index.html", "app.js", "db/0000_init.sql"]
        .into_iter()
        .map(|path| Entry {
            path: path.into(),
            data: read(path),
        })
        .collect();
    build_archive(files, manifest, &test_key()).expect("selftest bundle")
}

#[test]
fn the_embedded_bundle_is_what_the_sources_build() {
    let built = build();
    if std::env::var_os("HAEX_WRITE_SELFTEST_BUNDLE").is_some() {
        std::fs::write(committed(), &built).expect("write the bundle");
        return;
    }
    assert!(
        BUNDLE == built.as_slice(),
        "extensions/selftest/ and the embedded bundle differ; rebuild it with \
         HAEX_WRITE_SELFTEST_BUNDLE=1 (see extensions/selftest/SOURCE.md)"
    );
}

#[test]
fn the_embedded_bundle_declares_the_tool_and_the_suites_the_self_test_calls() {
    let bundle = verify_bundle(BUNDLE).expect("the bundle verifies");
    let manifest = Manifest::from_verified(&bundle).expect("manifest");

    let tool = manifest
        .tools
        .iter()
        .find(|tool| tool.name == TOOL)
        .expect("the tool");
    assert_eq!(tool.effect, ToolEffect::Read);
    assert_eq!(
        manifest
            .selftest_suites
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["files"]
    );
    let key: String = test_key()
        .verifying_key()
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(manifest.public_key.as_str(), key);
}
