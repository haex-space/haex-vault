//! A Sigstore bundle inside the archive (Abacus AI): the vendor publishes no listing and no
//! checksum, so the program is checked after unpacking, against the release identity and the
//! trust root shipped with this build. No request is made for the check.

use std::fs;
use std::path::Path;

use serde::Deserialize;
use sigstore_trust_root::TrustedRoot;
use sigstore_types::{Bundle, Sha256Hash};
use sigstore_verify::{VerificationPolicy, Verifier as BundleVerifier};

use super::super::catalog::{Artifact, BundleProof, VendorDefinition};
use super::super::install::InstallError;
use super::super::platform::PlatformKey;
use super::super::update_source::{at_version, UpdateSource, Verifier};
use super::{
    kind_of, listed, needs_avx2, plain_version, platform_among, unpacked_estimate, ANSWER_LIMIT,
};

/// Sigstore's public-good trust root (`sigstore/root-signing`, `targets/trusted_root.json`).
const TRUSTED_ROOT: &str = include_str!("../sigstore_root.json");

pub(super) fn newest(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Answer {
        result: Release,
    }
    #[derive(Deserialize)]
    struct Release {
        version: String,
    }
    let answer: Answer = serde_json::from_slice(body).ok()?;
    plain_version(&answer.result.version)
}

/// The archive of `version`. Its size is an estimate for the progress and the free-space check.
pub(super) fn artifact(
    vendor: &VendorDefinition,
    updates: &UpdateSource,
    version: &str,
    host: PlatformKey,
    avx2: bool,
) -> Result<(PlatformKey, Artifact), InstallError> {
    let Verifier::SigstoreBundle {
        identity,
        issuer,
        assets,
        bundle,
    } = &updates.verifier
    else {
        return Err(InstallError::UnknownVersion);
    };
    let key = platform_among(vendor, host, avx2, |key| assets.contains_key(key))?;
    let name = &assets[key.as_str()];
    let executable = vendor
        .executable_for(key)
        .ok_or(InstallError::UnsupportedPlatform)?;
    let artifact = Artifact {
        url: updates.download_url(version, key.as_str(), executable, name),
        sha256: String::new(),
        size: listed(vendor, key).map_or(0, |artifact| artifact.size),
        kind: kind_of(name),
        unpacked_size: unpacked_estimate(vendor, key),
        requires_avx2: needs_avx2(vendor, key),
        proof: Some(BundleProof {
            bundle: bundle.replace("{platform}", key.as_str()),
            identity: at_version(identity, version),
            issuer: issuer.clone(),
        }),
    };
    Ok((key, artifact))
}

/// Whether the program of SHA-256 `digest` is what `proof`'s bundle in `folder` says the release
/// identity signed.
pub fn verify_bundle(folder: &Path, digest: &str, proof: &BundleProof) -> Result<(), InstallError> {
    let refused = |_| InstallError::SignatureInvalid;
    let file = folder.join(&proof.bundle);
    let size = fs::metadata(&file).map_err(refused)?.len();
    if size > ANSWER_LIMIT as u64 {
        return Err(InstallError::SignatureInvalid);
    }
    let text = fs::read_to_string(&file).map_err(refused)?;
    let bundle = Bundle::from_json(&text).map_err(|_| InstallError::SignatureInvalid)?;
    let root = TrustedRoot::from_json(TRUSTED_ROOT).map_err(|e| InstallError::Io {
        reason: format!("sigstore trust root: {e}"),
    })?;
    let verifier = BundleVerifier::new(&root).map_err(|e| InstallError::Io {
        reason: format!("sigstore trust root: {e}"),
    })?;
    let digest = Sha256Hash::from_hex(digest).map_err(|_| InstallError::SignatureInvalid)?;
    let policy = VerificationPolicy::new(proof.identity.as_str(), proof.issuer.as_str());
    verifier
        .verify(digest, &bundle, &policy)
        .map_err(|_| InstallError::SignatureInvalid)?;
    Ok(())
}
