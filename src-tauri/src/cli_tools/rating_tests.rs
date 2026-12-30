//! The rating of a version (spec 122, T004).

use super::{rate, Rating};
use crate::cli_tools::catalog::{Catalog, VendorDefinition};
use crate::cli_tools::platform::PlatformKey;
use crate::cli_tools::update_source::Blocked;

fn claude() -> VendorDefinition {
    Catalog::shipped().vendor("claude").unwrap().clone()
}

#[test]
fn a_listed_version_is_tested_only_as_the_listed_program() {
    let claude = claude();
    let listed = &claude.versions[0];
    let sha256 = listed.platforms["linux-x64"].sha256.clone();
    let at = |hash: &str| {
        rate(
            &claude,
            &listed.version,
            Some((PlatformKey::LinuxX64, hash)),
        )
    };
    assert_eq!(rate(&claude, &listed.version, None), Rating::Tested);
    assert_eq!(at(&sha256), Rating::Tested);
    assert_eq!(at(&"0".repeat(64)), Rating::Untested);
}

#[test]
fn blocked_wins_over_minimum_and_both_win_over_the_list() {
    let mut claude = claude();
    assert_eq!(rate(&claude, "9.0.0", None), Rating::Untested);
    assert_eq!(rate(&claude, "2.0.0", None), Rating::BelowMinimum);
    claude.updates.as_mut().unwrap().blocked = vec![Blocked {
        from: "2.0.0".to_string(),
        to: "2.0.0".to_string(),
        reason: "broken".to_string(),
    }];
    assert_eq!(rate(&claude, "2.0.0", None), Rating::Blocked);
    assert!(!Rating::Blocked.may_start());
}

#[test]
fn a_vendor_without_an_update_source_refuses_no_version() {
    let mut codex = Catalog::shipped().vendor("codex").unwrap().clone();
    codex.updates = None;
    assert_eq!(rate(&codex, "0.0.1", None), Rating::Untested);
}
