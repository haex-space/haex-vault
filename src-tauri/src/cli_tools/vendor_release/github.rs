//! A GitHub release (Codex): the asset's digest as GitHub states it and the sum in the release's
//! checksum file must agree. Both come from GitHub, which spec 094 names as the weakness.

use serde::Deserialize;

use super::super::catalog::{Artifact, VendorDefinition};
use super::super::install::InstallError;
use super::super::platform::PlatformKey;
use super::super::update_source::{at_version, UpdateSource, Verifier};
use super::{client, fetch, kind_of, needs_avx2, plain_version, platform_among, unpacked_estimate};

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// The version of the latest release, unless it is a draft or a pre-release.
pub(super) fn newest(body: &[u8], tag_prefix: &str) -> Option<String> {
    let release: Release = serde_json::from_slice(body).ok()?;
    if release.draft || release.prerelease {
        return None;
    }
    plain_version(release.tag_name.strip_prefix(tag_prefix)?)
}

/// The sum a `sha256sum` file lists for `name`.
fn listed_sum<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (sum, file) = line.split_once(char::is_whitespace)?;
        (file.trim_start().trim_start_matches('*') == name).then_some(sum)
    })
}

pub(super) async fn artifact(
    vendor: &VendorDefinition,
    updates: &UpdateSource,
    version: &str,
    host: PlatformKey,
    avx2: bool,
) -> Result<(PlatformKey, Artifact), InstallError> {
    let Verifier::GithubRelease {
        release_url,
        checksums_url,
        tag_prefix,
        assets,
    } = &updates.verifier
    else {
        return Err(InstallError::UnknownVersion);
    };
    let key = platform_among(vendor, host, avx2, |key| assets.contains_key(key))?;
    let name = &assets[key.as_str()];
    let client = client(vendor)?;
    let body = fetch(&client, &at_version(release_url, version)).await?;
    let release: Release = serde_json::from_slice(&body).map_err(|_| InstallError::BadAnswer)?;
    if release.draft || release.prerelease || release.tag_name != format!("{tag_prefix}{version}") {
        return Err(InstallError::BadAnswer);
    }
    let asset = release
        .assets
        .iter()
        .find(|asset| &asset.name == name)
        .ok_or(InstallError::UnsupportedPlatform)?;
    let sums = fetch(&client, &at_version(checksums_url, version)).await?;
    let sums = String::from_utf8(sums).map_err(|_| InstallError::BadAnswer)?;

    let stated = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"));
    let (Some(stated), Some(listed)) = (stated, listed_sum(&sums, name)) else {
        return Err(InstallError::IntegrityMismatch);
    };
    if stated != listed
        || listed.len() != 64
        || !listed.bytes().all(|b| b.is_ascii_hexdigit())
        || asset.size == 0
    {
        return Err(InstallError::IntegrityMismatch);
    }

    let executable = vendor
        .executable_for(key)
        .ok_or(InstallError::UnsupportedPlatform)?;
    let artifact = Artifact {
        url: updates.download_url(version, key.as_str(), executable, name),
        sha256: listed.to_string(),
        size: asset.size,
        kind: kind_of(name),
        unpacked_size: unpacked_estimate(vendor, key),
        requires_avx2: needs_avx2(vendor, key),
        proof: None,
    };
    Ok((key, artifact))
}
