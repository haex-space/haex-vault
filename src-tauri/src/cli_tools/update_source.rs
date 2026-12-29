//! Where a version of a tool that haex-vault has not tested comes from, and which versions it
//! refuses (spec 122, `data-model.md`). Data of the shipped catalog: nothing fetched later may
//! change an address or the key.

use std::collections::BTreeMap;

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
    /// Where the newest published version is asked; how it answers goes with the verifier.
    pub latest_url: String,
    /// The download, with `{version}`, `{platform}`, `{executable}` and `{asset}`.
    pub download_url: String,
    /// What an unlisted download is checked against (FR-005).
    pub verifier: Verifier,
}

/// The vendor's own integrity data of a release.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Verifier {
    /// A manifest of checksums with a detached OpenPGP signature; the newest version is asked
    /// as plain text.
    OpenpgpManifest {
        /// With `{version}`; the signature lies at the same address plus `.sig`.
        manifest_url: String,
        /// The vendor's armored public key, and the fingerprint it must have (lowercase hex).
        release_key: String,
        release_key_fingerprint: String,
    },
    /// A GitHub release: its checksum file and the digest GitHub states for the asset must
    /// agree; the newest version is the latest release.
    GithubRelease {
        /// The release by its tag, with `{version}`.
        release_url: String,
        /// The release's checksum file, with `{version}`.
        checksums_url: String,
        /// What the tag holds before the version.
        tag_prefix: String,
        /// Per platform key, the asset's name.
        assets: BTreeMap<String, String>,
    },
    /// A Sigstore bundle inside the archive, over the program, by one release identity; the
    /// newest version is asked as the vendor's install script does.
    SigstoreBundle {
        /// The signing identity, with `{version}`.
        identity: String,
        issuer: String,
        /// Per platform key, the asset's name.
        assets: BTreeMap<String, String>,
        /// The bundle's file in the archive, with `{platform}`.
        bundle: String,
    },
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

    pub fn download_url(
        &self,
        version: &str,
        platform: &str,
        executable: &str,
        asset: &str,
    ) -> String {
        self.download_url
            .replace("{version}", version)
            .replace("{platform}", platform)
            .replace("{executable}", executable)
            .replace("{asset}", asset)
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
        let mut addresses = vec![
            self.latest_url.clone(),
            self.download_url("1.0.0", "linux-x64", "tool", "tool"),
        ];
        match &self.verifier {
            Verifier::OpenpgpManifest {
                manifest_url,
                release_key,
                release_key_fingerprint,
            } => {
                addresses.push(at_version(manifest_url, "1.0.0"));
                pinned_key(release_key, release_key_fingerprint)?;
            }
            Verifier::GithubRelease {
                release_url,
                checksums_url,
                assets,
                ..
            } => {
                addresses.push(at_version(release_url, "1.0.0"));
                addresses.push(at_version(checksums_url, "1.0.0"));
                known_assets(vendor, assets)?;
            }
            Verifier::SigstoreBundle {
                identity,
                issuer,
                assets,
                bundle,
            } => {
                if !identity.contains("{version}") || issuer.is_empty() || bundle.is_empty() {
                    return Err("a bundle needs a versioned identity, an issuer and a file".into());
                }
                known_assets(vendor, assets)?;
            }
        }
        for address in addresses {
            check_url(&address, &vendor.download_hosts, loopback)?;
        }
        Ok(())
    }
}

/// `template` with the version put in.
pub fn at_version(template: &str, version: &str) -> String {
    template.replace("{version}", version)
}

/// The vendor's key, refused when it is not the pinned one.
pub fn pinned_key(armored: &str, fingerprint: &str) -> Result<SignedPublicKey, String> {
    let (key, _) = SignedPublicKey::from_string(armored)
        .map_err(|_| "release_key is not an armored public key".to_string())?;
    if format!("{:x}", key.fingerprint()) != fingerprint {
        return Err("release_key does not have the pinned fingerprint".to_string());
    }
    Ok(key)
}

/// Every asset is a `tar.gz` or a `zip` for a platform the vendor has a program path for.
fn known_assets(
    vendor: &VendorDefinition,
    assets: &BTreeMap<String, String>,
) -> Result<(), String> {
    for (platform, asset) in assets {
        if !vendor.executable.contains_key(platform) {
            return Err(format!("asset of {platform}: no executable path"));
        }
        if !asset.ends_with(".tar.gz") && !asset.ends_with(".zip") {
            return Err(format!("asset {asset} is neither a tar.gz nor a zip"));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "update_source_tests.rs"]
mod tests;
