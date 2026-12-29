//! Getting the package into staging: the download, the reading of its failures, the integrity check and the unpacking.

use super::super::catalog::{Artifact, ArtifactKind, BundleProof};
use super::super::unpack::{place_file, unpack_tar_gz, unpack_zip, UnpackError};
use super::super::vendor_release;
use super::{io_error, InstallContext, InstallError, Phase, Progress};
use crate::error::HaexError;
use crate::models::{download, hash};
use std::fs::{self};
use std::path::Path;
use tokio_util::sync::CancellationToken;

pub(super) async fn download_artifact<F>(
    ctx: &InstallContext,
    destination: &Path,
    cancel: &CancellationToken,
    progress: &mut F,
) -> Result<(), InstallError>
where
    F: FnMut(Progress) + Send,
{
    let total = ctx.artifact.size;
    let limit = byte_limit(&ctx.artifact);
    let too_long = CancellationToken::new();
    let report = |p: download::DownloadProgress| {
        if p.bytes_downloaded > limit {
            too_long.cancel();
        }
        progress(Progress {
            phase: Phase::Downloading,
            bytes_done: p.bytes_downloaded,
            bytes_total: p.bytes_total.unwrap_or(total),
        });
    };
    // A vendor whose versions come from its own release host is followed to no other host (spec
    // 122 FR-007); the others (GitHub) redirect to their storage.
    let client = match &ctx.vendor.updates {
        Some(_) => Some(vendor_release::client(&ctx.vendor)?),
        None => None,
    };
    let transfer = async {
        let destination = destination.to_path_buf();
        match client {
            Some(client) => download::download_with(client, &ctx.artifact.url, destination, report)
                .await
                .map(drop),
            None => download::download_to_file(&ctx.artifact.url, destination, report)
                .await
                .map(drop),
        }
    };
    let outcome = tokio::select! {
        () = cancel.cancelled() => None,
        () = too_long.cancelled() => None,
        result = transfer => Some(result),
    };
    // A transfer can end in the same step that passed the limit.
    if too_long.is_cancelled() {
        download::discard_partial(destination).await;
        let _ = tokio::fs::remove_file(destination).await;
        return Err(InstallError::IntegrityMismatch);
    }
    match outcome {
        None => {
            download::discard_partial(destination).await;
            Err(InstallError::Cancelled)
        }
        Some(Ok(_)) => Ok(()),
        Some(Err(error)) => Err(classify_download_error(&error)),
    }
}

/// How many bytes a download may have before it is stopped, so that a host that never ends an
/// answer cannot fill the disk before the check. A listed download has exactly its listed size;
/// a signed one (`proof`) is not listed and may have twice the newest listed size.
fn byte_limit(artifact: &Artifact) -> u64 {
    const UNKNOWN_SIZE_LIMIT: u64 = 1 << 30;
    match (&artifact.proof, artifact.size) {
        (None, size) => size,
        (Some(_), 0) => UNKNOWN_SIZE_LIMIT,
        (Some(_), size) => size.saturating_mul(2),
    }
}

/// The downloader reports a failure as text; this reads the wording it uses for the cases a user
/// can act on (`models/download.rs`: `GET <url>: <error>` when the host cannot be reached, `GET
/// <url> returned status <code>` for an error answer, `stream:` and `body ended` for a cut
/// connection). The tests of this module run the real downloader against a local server, so a
/// change of that wording fails there.
pub(super) fn classify_download_error(error: &HaexError) -> InstallError {
    let reason = match error {
        HaexError::ModelDownload { reason } => reason.as_str(),
        other => return io_error("download", other),
    };
    if let Some((_, after)) = reason.split_once(" returned status ") {
        let status = after.split_whitespace().next().unwrap_or("?");
        return InstallError::ServerError {
            status: status.chars().filter(char::is_ascii_digit).collect(),
        };
    }
    if reason.starts_with("GET ")
        || reason.starts_with("stream:")
        || reason.starts_with("body ended")
    {
        return InstallError::Offline;
    }
    // A file system failure of the downloader: keep the kind, drop the path it names.
    InstallError::Io {
        reason: "the download could not be written".into(),
    }
}

/// Checks the download and returns its SHA-256 and size. A download whose sum is not known
/// before is checked after unpacking instead ([`verify_program`]).
pub(super) async fn verify(
    downloaded: &Path,
    artifact: &Artifact,
) -> Result<(String, u64), InstallError> {
    let path = downloaded.to_path_buf();
    let (sum, size) = tokio::task::spawn_blocking(move || {
        let sum = hash::sha256_file(&path)?;
        Ok::<_, HaexError>((sum, fs::metadata(&path).map(|meta| meta.len())?))
    })
    .await
    .map_err(|e| io_error("hash the download", e))?
    .map_err(|e| io_error("hash the download", e))?;
    if artifact.proof.is_some() || (sum == artifact.sha256 && size == artifact.size) {
        Ok((sum, size))
    } else {
        Err(InstallError::IntegrityMismatch)
    }
}

/// Checks the unpacked program against its bundle, before anything of it runs.
pub(super) async fn verify_program(
    staging: &Path,
    executable: &Path,
    proof: &BundleProof,
) -> Result<(), InstallError> {
    let (folder, program, proof) = (
        staging.to_path_buf(),
        executable.to_path_buf(),
        proof.clone(),
    );
    tokio::task::spawn_blocking(move || {
        let digest = hash::sha256_file(&program).map_err(|_| InstallError::SignatureInvalid)?;
        vendor_release::verify_bundle(&folder, &digest, &proof)
    })
    .await
    .map_err(|e| io_error("check the signature", e))?
}

pub(super) async fn unpack(
    ctx: &InstallContext,
    downloaded: &Path,
    staging: &Path,
    executable: &Path,
    cancel: &CancellationToken,
) -> Result<(), InstallError> {
    let result = match ctx.artifact.kind {
        ArtifactKind::File => {
            let (from, to) = (downloaded.to_path_buf(), executable.to_path_buf());
            tokio::task::spawn_blocking(move || place_file(&from, &to).map(|()| 0))
                .await
                .map_err(|e| io_error("place the program", e))?
        }
        ArtifactKind::TarGz | ArtifactKind::Zip => {
            let (archive, target) = (downloaded.to_path_buf(), staging.to_path_buf());
            let limit = ctx.artifact.unpacked_size.unwrap_or(0);
            let token = cancel.clone();
            let kind = ctx.artifact.kind;
            tokio::task::spawn_blocking(move || {
                let unpacked = match kind {
                    ArtifactKind::Zip => unpack_zip(&archive, &target, limit, &token),
                    _ => unpack_tar_gz(&archive, &target, limit, &token),
                };
                // The archive has served its purpose whatever the outcome.
                let _ = fs::remove_file(&archive);
                unpacked
            })
            .await
            .map_err(|e| io_error("unpack the package", e))?
        }
    };
    result.map(|_| ()).map_err(|error| match error {
        UnpackError::Refused(reason) => InstallError::UnpackRefused { reason },
        UnpackError::Cancelled => InstallError::Cancelled,
        UnpackError::Io(reason) => InstallError::Io { reason },
    })
}
