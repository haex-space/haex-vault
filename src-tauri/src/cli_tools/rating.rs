//! What haex-vault knows about one version of a tool (spec 122, FR-018).

use semver::Version;
use serde::Serialize;
use ts_rs::TS;

use super::catalog::VendorDefinition;
use super::platform::PlatformKey;

/// Only a `Tested` version has verified approvals (FR-010); `BelowMinimum` and `Blocked` are not
/// started (FR-011).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum Rating {
    Tested,
    Untested,
    BelowMinimum,
    Blocked,
}

impl Rating {
    pub fn may_start(self) -> bool {
        matches!(self, Self::Tested | Self::Untested)
    }
}

/// The rating of `version`. `installed` names the platform and the artifact hash of the
/// installation at hand: a listed version with another hash is not the tested program.
pub fn rate(
    vendor: &VendorDefinition,
    version: &str,
    installed: Option<(PlatformKey, &str)>,
) -> Rating {
    if let (Some(updates), Ok(parsed)) = (&vendor.updates, Version::parse(version)) {
        if updates.blocked_reason(&parsed).is_some() {
            return Rating::Blocked;
        }
        if updates.is_below_minimum(&parsed) {
            return Rating::BelowMinimum;
        }
    }
    let listed = vendor.versions.iter().any(|entry| entry.version == version);
    let same_program = installed.is_none_or(|(platform, sha256)| {
        vendor
            .artifact(version, platform)
            .is_some_and(|artifact| artifact.sha256 == sha256)
    });
    if listed && same_program {
        Rating::Tested
    } else {
        Rating::Untested
    }
}

#[cfg(test)]
#[path = "rating_tests.rs"]
mod tests;
