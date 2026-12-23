//! Where a version of a tool that haex-vault has not tested comes from, and which versions it
//! refuses (spec 122, `data-model.md`). Data of the shipped catalog: nothing fetched later may
//! change an address or the key.

use pgp::composed::{Deserializable, SignedPublicKey};
use pgp::types::KeyDetails;
use semver::Version;
use serde::Deserialize;

use super::catalog::{check_url, VendorDefinition};

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct UpdateSource {
    /// The oldest version the adapter works with.
    pub minimum: String,
    /// Versions known to be broken, never offered or started.
    #[serde(default)]
    pub blocked: Vec<Blocked>,
    /// Answers the newest published version as plain text.
    pub latest_url: String,
    /// The release manifest, with `{version}`; its detached signature lies at the same address
    /// plus `.sig`.
    pub manifest_url: String,
    /// The program, with `{version}`, `{platform}` and `{executable}`.
    pub download_url: String,
    /// The vendor's armored OpenPGP public key, and the fingerprint it must have (lowercase hex).
    pub release_key: String,
    pub release_key_fingerprint: String,
}

/// An inclusive range of broken versions.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Blocked {
    pub from: String,
    pub to: String,
    /// Shown to the person as it is.
    pub reason: String,
}

impl UpdateSource {
    /// The reason `version` is blocked, if it is.
    pub fn blocked_reason(&self, version: &Version) -> Option<&str> {
        self.blocked.iter().find_map(|range| {
            let from = Version::parse(&range.from).ok()?;
            let to = Version::parse(&range.to).ok()?;
            (from <= *version && *version <= to).then_some(range.reason.as_str())
        })
    }

    pub fn is_below_minimum(&self, version: &Version) -> bool {
        Version::parse(&self.minimum).is_ok_and(|minimum| *version < minimum)
    }

    pub fn manifest_url(&self, version: &str) -> String {
        self.manifest_url.replace("{version}", version)
    }

    pub fn download_url(&self, version: &str, platform: &str, executable: &str) -> String {
        self.download_url
            .replace("{version}", version)
            .replace("{platform}", platform)
            .replace("{executable}", executable)
    }

    /// The vendor's key, refused when it is not the pinned one.
    pub fn release_key(&self) -> Result<SignedPublicKey, String> {
        let (key, _) = SignedPublicKey::from_string(&self.release_key)
            .map_err(|_| "release_key is not an armored public key".to_string())?;
        let fingerprint = format!("{:x}", key.fingerprint());
        if fingerprint != self.release_key_fingerprint {
            return Err("release_key does not have the pinned fingerprint".to_string());
        }
        Ok(key)
    }

    pub(super) fn validate(&self, vendor: &VendorDefinition, loopback: bool) -> Result<(), String> {
        let parse = |text: &str| {
            Version::parse(text).map_err(|_| format!("{text:?} is not a semver version"))
        };
        let minimum = parse(&self.minimum)?;
        let tested = vendor
            .versions
            .iter()
            .map(|entry| parse(&entry.version))
            .collect::<Result<Vec<_>, _>>()?;
        if tested.iter().max().is_some_and(|newest| minimum > *newest) {
            return Err("minimum is above the newest tested version".to_string());
        }
        for range in &self.blocked {
            if parse(&range.from)? > parse(&range.to)? {
                return Err(format!("blocked range {} is reversed", range.from));
            }
            if range.reason.trim().is_empty() {
                return Err(format!("blocked range {} has no reason", range.from));
            }
        }
        if let Some(version) = tested.iter().find(|v| self.blocked_reason(v).is_some()) {
            return Err(format!("tested version {version} is blocked"));
        }
        for address in [
            self.latest_url.clone(),
            self.manifest_url("1.0.0"),
            self.download_url("1.0.0", "linux-x64", "tool"),
        ] {
            check_url(&address, &vendor.download_hosts, loopback)?;
        }
        self.release_key().map(drop)
    }
}

#[cfg(test)]
#[path = "update_source_tests.rs"]
mod tests;
