//! Getting the package into staging: the download, the reading of its failures, the integrity check and the unpacking.

use super::super::catalog::{Artifact, ArtifactKind};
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
    let report = |p: download::DownloadProgress| {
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
        result = transfer => Some(result),
    };
    match outcome {
        None => {
            download::discard_partial(destination).await;
            Err(InstallError::Cancelled)
        }
        Some(Ok(_)) => Ok(()),
        Some(Err(error)) => Err(classify_download_error(&error)),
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

pub(super) async fn verify(downloaded: &Path, artifact: &Artifact) -> Result<(), InstallError> {
    let (path, size) = (downloaded.to_path_buf(), artifact.size);
    let (sum, size_matches) = tokio::task::spawn_blocking(move || {
        let sum = hash::sha256_file(&path)?;
        Ok::<_, HaexError>((
            sum,
            fs::metadata(&path).is_ok_and(|meta| meta.len() == size),
        ))
    })
    .await
    .map_err(|e| io_error("hash the download", e))?
    .map_err(|e| io_error("hash the download", e))?;
    if sum == artifact.sha256 && size_matches {
        Ok(())
    } else {
        Err(InstallError::IntegrityMismatch)
    }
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
