//! A release manifest of checksums under the vendor's detached OpenPGP signature (Claude Code).

use std::collections::BTreeMap;

use pgp::composed::{Deserializable, DetachedSignature};
use serde::Deserialize;

use super::super::catalog::{Artifact, ArtifactKind, VendorDefinition};
use super::super::install::InstallError;
use super::super::platform::PlatformKey;
use super::super::update_source::{at_version, pinned_key, UpdateSource, Verifier};
use super::{client, fetch, needs_avx2, platform_among};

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

pub(super) async fn artifact(
    vendor: &VendorDefinition,
    updates: &UpdateSource,
    version: &str,
    host: PlatformKey,
    avx2: bool,
) -> Result<(PlatformKey, Artifact), InstallError> {
    let Verifier::OpenpgpManifest {
        manifest_url,
        release_key,
        release_key_fingerprint,
    } = &updates.verifier
    else {
        return Err(InstallError::UnknownVersion);
    };
    let client = client(vendor)?;
    let address = at_version(manifest_url, version);
    let body = fetch(&client, &address).await?;
    let signature = fetch(&client, &format!("{address}.sig")).await?;

    // The manifest counts only when the pinned key signed these very bytes.
    let key = pinned_key(release_key, release_key_fingerprint)
        .map_err(|_| InstallError::SignatureInvalid)?;
    let (signature, _) = DetachedSignature::from_reader_single(signature.as_slice())
        .map_err(|_| InstallError::SignatureInvalid)?;
    signature
        .verify(&key, &body)
        .map_err(|_| InstallError::SignatureInvalid)?;
    let manifest: Manifest = serde_json::from_slice(&body).map_err(|_| InstallError::BadAnswer)?;
    if manifest.version != version {
        return Err(InstallError::SignatureInvalid);
    }

    let key = platform_among(vendor, host, avx2, |key| {
        manifest.platforms.contains_key(key)
    })?;
    let platform = &manifest.platforms[key.as_str()];
    let executable = vendor
        .executable_for(key)
        .ok_or(InstallError::UnsupportedPlatform)?;
    let artifact = Artifact {
        url: updates.download_url(version, key.as_str(), executable, executable),
        sha256: platform.checksum.clone(),
        size: platform.size,
        kind: ArtifactKind::File,
        unpacked_size: None,
        requires_avx2: needs_avx2(vendor, key),
        proof: None,
    };
    Ok((key, artifact))
}
