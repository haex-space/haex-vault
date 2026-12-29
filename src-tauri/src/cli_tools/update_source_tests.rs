//! The shipped update source and its rules (spec 122, T003).

use semver::Version;

use super::{Blocked, Verifier};
use crate::cli_tools::catalog::{Catalog, VendorDefinition};

fn claude() -> VendorDefinition {
    Catalog::shipped().vendor("claude").unwrap().clone()
}

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

#[test]
fn claude_ships_with_its_pinned_key_and_addresses() {
    let claude = claude();
    let updates = claude.updates.as_ref().expect("claude can be updated");
    assert!(matches!(updates.verifier, Verifier::OpenpgpManifest { .. }));
    assert_eq!(updates.validate(&claude, false), Ok(()));
    assert_eq!(
        updates.download_url("2.1.400", "win32-x64", "claude.exe", "claude.exe"),
        "https://downloads.claude.ai/claude-code-releases/2.1.400/win32-x64/claude.exe"
    );
}

#[test]
fn a_blocked_range_and_the_minimum_are_inclusive_bounds() {
    let mut updates = claude().updates.unwrap();
    updates.blocked = vec![Blocked {
        from: "2.1.400".to_string(),
        to: "2.1.402".to_string(),
        reason: "broken".to_string(),
    }];
    assert_eq!(updates.blocked_reason(&version("2.1.400")), Some("broken"));
    assert_eq!(updates.blocked_reason(&version("2.1.402")), Some("broken"));
    assert_eq!(updates.blocked_reason(&version("2.1.403")), None);
    assert!(updates.is_below_minimum(&version("2.1.310")));
    assert!(!updates.is_below_minimum(&version("2.1.311")));
}

#[test]
fn an_address_off_the_hosts_a_blocked_tested_version_and_another_key_are_refused() {
    let claude = claude();
    let good = claude.updates.clone().unwrap();

    let mut elsewhere = good.clone();
    elsewhere.latest_url = "https://example.com/latest".to_string();
    assert!(elsewhere.validate(&claude, false).is_err());

    let mut blocked = good.clone();
    blocked.blocked = vec![Blocked {
        from: "2.1.0".to_string(),
        to: "2.2.0".to_string(),
        reason: "broken".to_string(),
    }];
    assert!(blocked.validate(&claude, false).is_err());

    let mut other_key = good;
    let Verifier::OpenpgpManifest {
        release_key_fingerprint,
        ..
    } = &mut other_key.verifier
    else {
        panic!("claude is checked by a signed manifest");
    };
    *release_key_fingerprint = "0".repeat(40);
    assert!(other_key.validate(&claude, false).is_err());
}

#[test]
fn codex_and_abacus_ship_with_their_way_of_checking() {
    for (vendor, host) in [("codex", "github.com"), ("abacusai", "static.abacus.ai")] {
        let definition = Catalog::shipped().vendor(vendor).unwrap().clone();
        let updates = definition.updates.as_ref().expect("can be updated");
        assert_eq!(updates.validate(&definition, false), Ok(()), "{vendor}");
        assert!(updates.download_url.contains(host), "{vendor}");
    }
}
