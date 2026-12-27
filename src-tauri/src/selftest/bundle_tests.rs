//! The embedded test extension (spec 111 T049, research A4): it verifies, it is signed with the
//! maintainers' key and its manifest declares what the self-test calls. Its sources, their tests and
//! the signing are in the repository haextension (`apps/haex-selftest`).

use super::bundle::BUNDLE;
use super::extension_discovery::TOOL;
use crate::extensions::bundle::{verify_bundle, Manifest, ToolEffect};

/// The public key of the test extension. A bundle signed with any other key is another extension.
const PUBLIC_KEY: &str = "3f5a563370e432e183f12befdc87d8fdc8e019c5161cb43c3da2fbf39252c04b";

#[test]
fn the_embedded_bundle_is_signed_by_the_maintainers_and_declares_what_the_self_test_calls() {
    let bundle = verify_bundle(BUNDLE).expect("the bundle verifies");
    assert_eq!(bundle.public_key, PUBLIC_KEY);
    let manifest = Manifest::from_verified(&bundle).expect("manifest");
    assert_eq!(manifest.name.as_str(), "selftest");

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
}
