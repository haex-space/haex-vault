//! The catalog: which CLI tools haex-vault can install into a vault and which versions of each it has
//! tested (spec 094 FR-009, FR-015, `data-model.md`).
//!
//! It is data shipped with haex-vault (`catalog.json`, written by `scripts/cli-tools/add-version.ts`
//! from signature-checked vendor data). An install only ever takes a version of this list, and
//! checks the download against the SHA-256 listed here, so the check does not depend on the
//! vendor's server at install time (spec FR-006). Adding a vendor is adding data; nothing in the
//! install, update, removal or path logic names a vendor.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use semver::Version;
use serde::Deserialize;

use super::platform::PlatformKey;
use super::update_source::UpdateSource;

const EMBEDDED: &str = include_str!("catalog.json");

/// The only catalog format this code reads.
const SCHEMA: u32 = 1;

/// The shipped catalog was rejected: a bug in the data, caught by a test over the shipped file.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("catalog: {0}")]
pub struct CatalogError(String);

/// Every vendor haex-vault can install a tool for.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub schema: u32,
    pub vendors: Vec<VendorDefinition>,
}

/// One vendor's tool: where it comes from, how it is started and the tested versions.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VendorDefinition {
    /// The id the delegate adapter and the provider row use (`claude`, `codex`).
    pub vendor: String,
    pub display_name: String,
    /// The hosts a download URL of this vendor may name.
    pub download_hosts: Vec<String>,
    /// Per platform key, the program's path inside an installation, relative to its folder.
    pub executable: BTreeMap<String, String>,
    /// Variables always set on the tool (its own update switch).
    #[serde(default)]
    pub env_set: Vec<EnvPair>,
    /// Arguments always passed before the tool's own (its update and plugin switches).
    #[serde(default)]
    pub config_args: Vec<String>,
    /// Host variables removed before the start: the ones that decide which account or endpoint
    /// the tool talks to.
    #[serde(default)]
    pub env_remove_prefixes: Vec<String>,
    /// The variable the tool reads its configuration folder from; it points at the run folder.
    pub config_env: String,
    /// Further variables that point at the run's temp folder (a tool's own temp location).
    #[serde(default)]
    pub tmp_env: Vec<String>,
    /// The tested versions, newest first. Empty while a vendor's definition ships before its first
    /// measured version (spec 096 D8): the status reads `no_tested_version` and nothing installs.
    pub versions: Vec<CatalogVersion>,
    /// Where a version that is not listed comes from (spec 122). Without it only listed versions
    /// install.
    #[serde(default)]
    pub updates: Option<UpdateSource>,
    /// What a package of this vendor must say about its layout (spec 122 FR-017).
    #[serde(default)]
    pub layout: Option<Layout>,
}

/// A field of a file in the package and the number it must hold.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub file: String,
    pub field: String,
    pub value: u64,
}

/// A variable set on the tool.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EnvPair {
    pub name: String,
    pub value: String,
}

/// One tested version with its artifact per platform key.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CatalogVersion {
    pub version: String,
    pub platforms: BTreeMap<String, Artifact>,
}

/// What a download is and how it is checked.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub url: String,
    /// 64 lowercase hex characters.
    pub sha256: String,
    /// The size of the download in bytes.
    pub size: u64,
    pub kind: ArtifactKind,
    /// Bytes on disk after unpacking, for the free-space check; required for a `tar.gz` and a `zip`.
    #[serde(default)]
    pub unpacked_size: Option<u64>,
    /// The program needs a CPU with AVX2, so a host without it gets no offer for this artifact
    /// (spec 096 D3: a vendor whose only other build for the platform is not offered).
    #[serde(default)]
    pub requires_avx2: bool,
    /// Set for a download whose size and hash are not known before: its program is checked
    /// against the bundle inside it (spec 122 research R10). Never part of a catalog.
    #[serde(skip)]
    pub proof: Option<BundleProof>,
}

/// What the program of an unpacked archive must be signed by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleProof {
    /// The bundle's file in the archive.
    pub bundle: String,
    pub identity: String,
    pub issuer: String,
}

/// How a download becomes an installation.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
pub enum ArtifactKind {
    /// The program itself, placed under its executable name.
    #[serde(rename = "file")]
    File,
    /// A package, unpacked into the installation folder.
    #[serde(rename = "tar.gz")]
    TarGz,
    /// A zip package, unpacked into the installation folder (the Windows builds, spec 096).
    #[serde(rename = "zip")]
    Zip,
}

/// The newest listed version that has a program this device may run.
#[derive(Debug, Clone, Copy)]
pub struct Resolved<'a> {
    pub version: &'a CatalogVersion,
    /// The key the program is listed under: the device's own, or the key it falls back to.
    pub platform: PlatformKey,
    pub artifact: &'a Artifact,
}

impl Catalog {
    /// The catalog shipped with this build.
    ///
    /// # Panics
    ///
    /// When the embedded file is invalid. A test over the shipped file keeps that from reaching
    /// a release.
    pub fn shipped() -> &'static Catalog {
        static SHIPPED: OnceLock<Catalog> = OnceLock::new();
        SHIPPED
            .get_or_init(|| Self::parse(EMBEDDED).unwrap_or_else(|error| panic!("shipped {error}")))
    }

    /// The catalog in use: the stand-in of an e2e run (debug builds only), else the shipped one.
    pub fn active() -> &'static Catalog {
        super::stand_in::active().unwrap_or_else(Self::shipped)
    }

    /// Reads and validates a catalog; tests call it with their own JSON.
    pub fn parse(json: &str) -> Result<Catalog, CatalogError> {
        Self::parse_with(json, false)
    }

    /// As [`Catalog::parse`], but a download may come from this device over plain HTTP: for the
    /// local server of an e2e run, never for a catalog that ships.
    pub fn parse_loopback(json: &str) -> Result<Catalog, CatalogError> {
        Self::parse_with(json, true)
    }

    fn parse_with(json: &str, loopback: bool) -> Result<Catalog, CatalogError> {
        let catalog: Catalog =
            serde_json::from_str(json).map_err(|error| CatalogError(error.to_string()))?;
        catalog.validate(loopback)?;
        Ok(catalog)
    }

    /// The vendor with this id.
    pub fn vendor(&self, vendor: &str) -> Option<&VendorDefinition> {
        self.vendors.iter().find(|entry| entry.vendor == vendor)
    }

    fn validate(&self, loopback: bool) -> Result<(), CatalogError> {
        if self.schema != SCHEMA {
            return Err(fail(format!("schema {} is not {SCHEMA}", self.schema)));
        }
        for (index, vendor) in self.vendors.iter().enumerate() {
            if self.vendors[..index]
                .iter()
                .any(|earlier| earlier.vendor == vendor.vendor)
            {
                return Err(fail(format!("vendor {} is listed twice", vendor.vendor)));
            }
            vendor.validate(loopback)?;
        }
        Ok(())
    }
}

impl CatalogVersion {
    /// The artifact this version offers a device of key `host`, and the key it is listed under:
    /// the host's variant when the vendor lists one, else the base key. An artifact that needs
    /// AVX2 is not offered to a device without it (`avx2` is that device's answer).
    pub fn artifact_for(&self, host: PlatformKey, avx2: bool) -> Option<(PlatformKey, &Artifact)> {
        host.candidates().into_iter().find_map(|key| {
            let artifact = self.platforms.get(key.as_str())?;
            (avx2 || !artifact.requires_avx2).then_some((key, artifact))
        })
    }
}

impl VendorDefinition {
    /// The artifact of `version` listed for `platform` or the key it falls back to, `None` when the
    /// vendor has none for it.
    pub fn artifact(&self, version: &str, platform: PlatformKey) -> Option<&Artifact> {
        let entry = self
            .versions
            .iter()
            .find(|entry| entry.version == version)?;
        platform
            .candidates()
            .into_iter()
            .find_map(|key| entry.platforms.get(key.as_str()))
    }

    /// The program's path inside an installation on `platform`, looked up like [`Self::artifact`].
    pub fn executable_for(&self, platform: PlatformKey) -> Option<&str> {
        platform
            .candidates()
            .into_iter()
            .find_map(|key| self.executable.get(key.as_str()))
            .map(String::as_str)
    }

    /// The newest listed version that has a program a device of key `host` may run.
    pub fn newest_for(&self, host: PlatformKey, avx2: bool) -> Option<Resolved<'_>> {
        self.versions.iter().find_map(|version| {
            let (platform, artifact) = version.artifact_for(host, avx2)?;
            Some(Resolved {
                version,
                platform,
                artifact,
            })
        })
    }

    fn validate(&self, loopback: bool) -> Result<(), CatalogError> {
        let name = &self.vendor;
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        {
            return Err(fail(format!(
                "vendor id {name:?} is not lowercase letters and digits"
            )));
        }
        if self.download_hosts.is_empty() {
            return Err(fail(format!("{name}: no download host listed")));
        }
        if self.config_env.is_empty() {
            return Err(fail(format!("{name}: config_env is empty")));
        }
        for key in self.executable.keys() {
            if PlatformKey::parse(key).is_none() {
                return Err(fail(format!(
                    "{name}: unknown platform key {key} in executable"
                )));
            }
        }
        let mut previous: Option<Version> = None;
        for entry in &self.versions {
            let version = Version::parse(&entry.version)
                .map_err(|_| fail(format!("{name}: {} is not a semver version", entry.version)))?;
            if previous.as_ref().is_some_and(|newer| *newer <= version) {
                return Err(fail(format!(
                    "{name}: versions must be strictly descending, {} breaks it",
                    entry.version
                )));
            }
            previous = Some(version);
            self.validate_version(entry, loopback)?;
        }
        if let Some(updates) = &self.updates {
            updates
                .validate(self, loopback)
                .map_err(|reason| fail(format!("{name}: updates: {reason}")))?;
        }
        Ok(())
    }

    fn validate_version(&self, entry: &CatalogVersion, loopback: bool) -> Result<(), CatalogError> {
        let name = &self.vendor;
        if entry.platforms.is_empty() {
            return Err(fail(format!(
                "{name} {}: no platform listed",
                entry.version
            )));
        }
        for (key, artifact) in &entry.platforms {
            let at = format!("{name} {} {key}", entry.version);
            if PlatformKey::parse(key).is_none() {
                return Err(fail(format!("{at}: unknown platform key")));
            }
            if !self.executable.contains_key(key) {
                return Err(fail(format!("{at}: no executable path for this platform")));
            }
            artifact.validate(&at, &self.download_hosts, loopback)?;
        }
        Ok(())
    }
}

impl Artifact {
    fn validate(&self, at: &str, hosts: &[String], loopback: bool) -> Result<(), CatalogError> {
        check_url(&self.url, hosts, loopback).map_err(|reason| fail(format!("{at}: {reason}")))?;
        let hex = self.sha256.len() == 64
            && self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !hex {
            return Err(fail(format!(
                "{at}: sha256 is not 64 lowercase hex characters"
            )));
        }
        if self.size == 0 {
            return Err(fail(format!("{at}: size is 0")));
        }
        match (self.kind, self.unpacked_size) {
            (ArtifactKind::TarGz, None) => Err(fail(format!("{at}: a tar.gz needs unpacked_size"))),
            (ArtifactKind::Zip, None) => Err(fail(format!("{at}: a zip needs unpacked_size"))),
            (ArtifactKind::File, Some(_)) => {
                Err(fail(format!("{at}: a file has no unpacked_size")))
            }
            _ => Ok(()),
        }
    }
}

/// A download address is https on a listed host; `loopback` also takes this device over plain
/// HTTP (an e2e run).
pub(super) fn check_url(address: &str, hosts: &[String], loopback: bool) -> Result<(), String> {
    let url = url::Url::parse(address).map_err(|_| "url is not a URL".to_string())?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("download URL contains credentials".to_string());
    }
    let host = url.host_str().unwrap_or_default();
    let local = loopback && url.scheme() == "http" && matches!(host, "127.0.0.1" | "localhost");
    if local {
        return Ok(());
    }
    if url.scheme() != "https" || url.port().is_some() {
        return Err("url is not https".to_string());
    }
    if !hosts.iter().any(|allowed| allowed == host) {
        return Err(format!("host {host} is not a download host of the vendor"));
    }
    Ok(())
}

fn fail(message: String) -> CatalogError {
    CatalogError(message)
}

#[cfg(test)]
#[path = "catalog_tests.rs"]
mod tests;
