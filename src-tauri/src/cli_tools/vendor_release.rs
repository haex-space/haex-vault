//! Asking a vendor about its releases (spec 122 FR-001, FR-005, FR-012 to FR-015).
//!
//! Two questions, each only on the person's action: the check asks which version is newest (one
//! request, kept for an hour in the vendor's folder of the vault), and an install of a version
//! that is not listed reads the release manifest, whose detached signature must be the pinned
//! key's. Requests carry nothing about the vault, the account or the device, and follow
//! redirects only to hosts of the vendor's definition.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pgp::composed::{Deserializable, DetachedSignature};
use reqwest::{redirect, Client};
use semver::Version;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::catalog::{check_url, Artifact, ArtifactKind, VendorDefinition};
use super::install::InstallError;
use super::platform::PlatformKey;
use super::update_source::UpdateSource;

/// Where the last answer of the check is kept, in the vendor's folder of the vault.
const ANSWER_FILE: &str = "latest.json";
/// How long an answer is used before the vendor is asked again, unless the person asks.
const ANSWER_LIFETIME: Duration = Duration::from_secs(60 * 60);
/// A manifest, a signature or a version is small; anything larger is not one.
const ANSWER_LIMIT: usize = 1 << 20;
const VERSION_LIMIT: usize = 32;

/// The vendor's newest version and when it was asked (seconds since 1970).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub version: String,
    pub checked_at: u64,
}

/// The last answer kept in `vendor_dir`, however old.
pub fn last_answer(vendor_dir: &Path) -> Option<Answer> {
    let text = fs::read_to_string(vendor_dir.join(ANSWER_FILE)).ok()?;
    let answer: Answer = serde_json::from_str(&text).ok()?;
    plain_version(&answer.version)?;
    Some(answer)
}

/// Asks the vendor for its newest version, unless the kept answer is young enough and `force` is
/// off. A failure leaves the kept answer as it was. A vendor without an update source is not
/// asked.
pub async fn check(
    vendor: &VendorDefinition,
    vendor_dir: &Path,
    force: bool,
) -> Result<Option<Answer>, InstallError> {
    let Some(updates) = &vendor.updates else {
        return Ok(None);
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    if !force {
        if let Some(kept) = last_answer(vendor_dir) {
            if now.saturating_sub(kept.checked_at) < ANSWER_LIFETIME.as_secs() {
                return Ok(Some(kept));
            }
        }
    }
    let body = fetch(&client(vendor)?, &updates.latest_url).await?;
    let version = std::str::from_utf8(&body)
        .ok()
        .and_then(|text| plain_version(text.trim()))
        .ok_or(InstallError::BadAnswer)?;
    let answer = Answer {
        version,
        checked_at: now,
    };
    let written = serde_json::to_vec(&answer)
        .map_err(std::io::Error::from)
        .and_then(|bytes| {
            fs::create_dir_all(vendor_dir)?;
            // Written aside and renamed, so that a failed write keeps the answer there was.
            let aside = vendor_dir.join(format!("{ANSWER_FILE}.{}.tmp", Uuid::new_v4().simple()));
            fs::write(&aside, bytes)
                .and_then(|()| fs::rename(&aside, vendor_dir.join(ANSWER_FILE)))
                .inspect_err(|_| {
                    let _ = fs::remove_file(&aside);
                })
        });
    written.map_err(|error| InstallError::Io {
        reason: format!("keep the answer: {error}"),
    })?;
    Ok(Some(answer))
}

/// A release version: semver without a pre-release, of a length a version has.
fn plain_version(text: &str) -> Option<String> {
    let version = Version::parse(text).ok()?;
    (text.len() <= VERSION_LIMIT && version.pre.is_empty() && version.build.is_empty())
        .then(|| text.to_string())
}

#[derive(Debug, Deserialize)]
struct Manifest {
    version: String,
    platforms: BTreeMap<String, ManifestPlatform>,
}

#[derive(Debug, Deserialize)]
struct ManifestPlatform {
    checksum: String,
    size: u64,
}

/// The program of `version` for a device of key `host`, from the vendor's signed manifest.
pub async fn verified_artifact(
    vendor: &VendorDefinition,
    version: &str,
    host: PlatformKey,
    avx2: bool,
) -> Result<(PlatformKey, Artifact), InstallError> {
    let updates = vendor
        .updates
        .as_ref()
        .ok_or(InstallError::UnknownVersion)?;
    // The version goes into an address: only a plain one.
    let version = plain_version(version).ok_or(InstallError::UnknownVersion)?;
    let client = client(vendor)?;
    let address = updates.manifest_url(&version);
    let body = fetch(&client, &address).await?;
    let signature = fetch(&client, &format!("{address}.sig")).await?;
    let manifest = verified_manifest(updates, &body, &signature, &version)?;
    artifact_from(vendor, updates, &manifest, host, avx2)
}

/// The manifest, only when the pinned key signed these very bytes and it is about `version`.
fn verified_manifest(
    updates: &UpdateSource,
    body: &[u8],
    signature: &[u8],
    version: &str,
) -> Result<Manifest, InstallError> {
    let key = updates
        .release_key()
        .map_err(|_| InstallError::SignatureInvalid)?;
    let (signature, _) = DetachedSignature::from_reader_single(signature)
        .map_err(|_| InstallError::SignatureInvalid)?;
    signature
        .verify(&key, body)
        .map_err(|_| InstallError::SignatureInvalid)?;
    let manifest: Manifest = serde_json::from_slice(body).map_err(|_| InstallError::BadAnswer)?;
    if manifest.version != version {
        return Err(InstallError::SignatureInvalid);
    }
    Ok(manifest)
}

fn artifact_from(
    vendor: &VendorDefinition,
    updates: &UpdateSource,
    manifest: &Manifest,
    host: PlatformKey,
    avx2: bool,
) -> Result<(PlatformKey, Artifact), InstallError> {
    // As for a listed version: the device's own key, else the one it falls back to. A listed
    // program that needs AVX2 says the same of the vendor's unlisted ones.
    let found = host.candidates().into_iter().find_map(|key| {
        let platform = manifest.platforms.get(key.as_str())?;
        (avx2 || !needs_avx2(vendor, key)).then_some((key, platform))
    });
    let (key, platform) = found.ok_or(InstallError::UnsupportedPlatform)?;
    let executable = vendor
        .executable_for(key)
        .ok_or(InstallError::UnsupportedPlatform)?;
    let artifact = Artifact {
        url: updates.download_url(&manifest.version, key.as_str(), executable),
        sha256: platform.checksum.clone(),
        size: platform.size,
        kind: ArtifactKind::File,
        unpacked_size: None,
        requires_avx2: needs_avx2(vendor, key),
    };
    check_url(
        &artifact.url,
        &vendor.download_hosts,
        cfg!(debug_assertions),
    )
    .map_err(|_| InstallError::BadAnswer)?;
    Ok((key, artifact))
}

/// Whether the newest listed program of `key` needs AVX2.
pub fn needs_avx2(vendor: &VendorDefinition, key: PlatformKey) -> bool {
    vendor
        .versions
        .iter()
        .find_map(|entry| entry.platforms.get(key.as_str()))
        .is_some_and(|artifact| artifact.requires_avx2)
}

/// A client that follows redirects only to hosts of this vendor, under a generic name.
pub fn client(vendor: &VendorDefinition) -> Result<Client, InstallError> {
    let hosts = vendor.download_hosts.clone();
    Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .user_agent("haex")
        .redirect(redirect::Policy::custom(move |attempt| {
            let allowed = attempt.previous().len() < 5
                && check_url(attempt.url().as_str(), &hosts, cfg!(debug_assertions)).is_ok();
            if allowed {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|error| InstallError::Io {
            reason: format!("http client: {error}"),
        })
}

async fn fetch(client: &Client, address: &str) -> Result<Vec<u8>, InstallError> {
    let mut response = client
        .get(address)
        .send()
        .await
        .map_err(|_| InstallError::Offline)?;
    let status = response.status();
    if !status.is_success() {
        return Err(InstallError::ServerError {
            status: status.as_u16().to_string(),
        });
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| InstallError::Offline)? {
        if body.len() + chunk.len() > ANSWER_LIMIT {
            return Err(InstallError::BadAnswer);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
#[path = "vendor_release_tests.rs"]
mod tests;
