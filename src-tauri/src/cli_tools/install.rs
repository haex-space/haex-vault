//! Installing one version of a tool into a vault (spec 094 FR-005 to FR-007, FR-022).
//!
//! The steps, each of which can end the attempt without touching what is installed:
//! take the install lock of the vendor and vault, check the free space, download into a staging
//! folder, check the SHA-256 against the catalog, unpack, run the program once for its version
//! under the same containment as a real run, write `install.json`, and publish with one rename.
//! An interrupted attempt leaves only a `.staging` folder, which is removed here on any error and
//! by the sweep at the next vault open after a kill. Nothing here names a vendor; everything a
//! vendor needs comes from its catalog definition.
//!
//! Log lines and records carry the vendor id, the version and a fixed code, never a path or the
//! vault's name (spec FR-019).

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::catalog::{Artifact, ArtifactKind, VendorDefinition};
use super::containment::Containment;
use super::installed::{
    self, Found, InstallMarker, Installation, InstalledFile, BACKUP_SUFFIX, STAGING_SUFFIX,
};
use super::platform::PlatformKey;
use super::record::Record;
use super::selection;
use crate::models::download_check;

mod artifact;
mod layout;
mod start_check;

use artifact::{download_artifact, unpack, verify, verify_program};
#[cfg(all(test, unix))]
use start_check::spawn_retrying_busy;
use start_check::start_check;

/// The lock file of a vendor in a vault: one install at a time.
const LOCK_FILE: &str = ".install.lock";
/// Where a package is downloaded to inside its staging folder, until it is unpacked.
const DOWNLOAD_FILE: &str = ".haex-download";

/// Where an install is, for the progress shown in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Downloading,
    Verifying,
    Unpacking,
    Publishing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub phase: Phase,
    pub bytes_done: u64,
    /// The bytes the download will have; 0 outside the download phase.
    pub bytes_total: u64,
}

/// Why an install, an update or a revert ended without the change the person asked for. The codes are stable and shown to the user
/// through their translations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InstallError {
    #[error("cli_tools.unknown_vendor: no tool of this name is listed")]
    UnknownVendor,
    #[error("cli_tools.unknown_version: that version is not on the list")]
    UnknownVersion,
    #[error("cli_tools.unsupported_platform: no program of this vendor for this device")]
    UnsupportedPlatform,
    #[error("cli_tools.no_tested_version: this tool has no tested version yet")]
    NoTestedVersion,
    #[error("cli_tools.locked: another install of this tool runs in this vault")]
    Locked,
    #[error("cli_tools.no_space: {needed} bytes needed, {free} free")]
    NoSpace { needed: u64, free: u64 },
    #[error("cli_tools.offline: the release host cannot be reached")]
    Offline,
    #[error("cli_tools.server_error: the release host answered with status {status}")]
    ServerError { status: String },
    #[error("cli_tools.integrity_mismatch: the download does not match the listed checksum")]
    IntegrityMismatch,
    #[error("cli_tools.unpack_refused: {reason}")]
    UnpackRefused { reason: String },
    #[error("cli_tools.smoke_failed: {reason}")]
    SmokeFailed { reason: &'static str },
    #[error("cli_tools.unconfirmed_update: the version in use has not ended a run yet")]
    UnconfirmedUpdate,
    #[error("cli_tools.version_in_use: a run still uses the previous version")]
    VersionInUse,
    #[error("cli_tools.nothing_to_revert: there is no unconfirmed update to go back from")]
    NothingToRevert,
    #[error("cli_tools.in_use: a run of this tool is in progress")]
    InUse,
    #[error("cli_tools.bad_answer: the vendor's answer is not a release")]
    BadAnswer,
    #[error("cli_tools.signature_invalid: the release is not signed by the vendor's key")]
    SignatureInvalid,
    #[error("cli_tools.untested_not_accepted: this version is not tested and was not confirmed")]
    UntestedNotAccepted,
    #[error("cli_tools.below_minimum: this version is older than the tool can be used with")]
    BelowMinimum,
    #[error("cli_tools.blocked: {reason}")]
    Blocked { reason: String },
    #[error("cli_tools.cancelled: the install was cancelled")]
    Cancelled,
    #[error("cli_tools.io_error: {reason}")]
    Io { reason: String },
}

impl InstallError {
    /// The stable machine code, `cli_tools.<name>`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownVendor => "cli_tools.unknown_vendor",
            Self::UnknownVersion => "cli_tools.unknown_version",
            Self::UnsupportedPlatform => "cli_tools.unsupported_platform",
            Self::NoTestedVersion => "cli_tools.no_tested_version",
            Self::Locked => "cli_tools.locked",
            Self::NoSpace { .. } => "cli_tools.no_space",
            Self::Offline => "cli_tools.offline",
            Self::ServerError { .. } => "cli_tools.server_error",
            Self::IntegrityMismatch => "cli_tools.integrity_mismatch",
            Self::UnpackRefused { .. } => "cli_tools.unpack_refused",
            Self::SmokeFailed { .. } => "cli_tools.smoke_failed",
            Self::UnconfirmedUpdate => "cli_tools.unconfirmed_update",
            Self::VersionInUse => "cli_tools.version_in_use",
            Self::NothingToRevert => "cli_tools.nothing_to_revert",
            Self::InUse => "cli_tools.in_use",
            Self::BadAnswer => "cli_tools.bad_answer",
            Self::SignatureInvalid => "cli_tools.signature_invalid",
            Self::UntestedNotAccepted => "cli_tools.untested_not_accepted",
            Self::BelowMinimum => "cli_tools.below_minimum",
            Self::Blocked { .. } => "cli_tools.blocked",
            Self::Cancelled => "cli_tools.cancelled",
            Self::Io { .. } => "cli_tools.io_error",
        }
    }
}

fn io_error(context: &str, error: impl std::fmt::Display) -> InstallError {
    InstallError::Io {
        reason: format!("{context}: {error}"),
    }
}

/// Everything one install needs. The catalog entry is resolved by the caller, so this takes the
/// artifact as it is (a test points it at a local server).
pub struct InstallContext {
    pub vendor: Arc<VendorDefinition>,
    pub version: String,
    pub artifact: Artifact,
    pub platform: PlatformKey,
    /// `<vault>/cli-tools/<vendor>/`.
    pub vendor_dir: PathBuf,
    /// `<vault>/home/` and `<vault>/home/run/`, for the start check.
    pub home: PathBuf,
    pub run_root: PathBuf,
    pub containment: Arc<dyn Containment>,
    pub record: Record,
}

/// Held while an install of one vendor runs in one vault; the file lock ends with it.
struct InstallLock(File);

impl Drop for InstallLock {
    fn drop(&mut self) {
        // A forked child can still hold the descriptor until it executes the next program.
        if let Err(error) = self.0.unlock() {
            log::warn!("could not release the CLI tool install lock: {error}");
        }
    }
}

fn lock(vendor_dir: &Path) -> Result<InstallLock, InstallError> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(vendor_dir.join(LOCK_FILE))
        .map_err(|e| io_error("open the install lock", e))?;
    match file.try_lock() {
        Ok(()) => Ok(InstallLock(file)),
        Err(fs::TryLockError::WouldBlock) => Err(InstallError::Locked),
        Err(fs::TryLockError::Error(e)) => Err(io_error("take the install lock", e)),
    }
}

/// Installs `ctx.version` of the vendor's tool. Returns the installation that is now in place, or
/// the reason it is not; in either case no staging folder of this attempt is left behind.
pub async fn install<F>(
    ctx: &InstallContext,
    cancel: &CancellationToken,
    mut progress: F,
) -> Result<Installation, InstallError>
where
    F: FnMut(Progress) + Send,
{
    let fields = [
        ("vendor", ctx.vendor.vendor.as_str()),
        ("version", ctx.version.as_str()),
    ];
    ctx.record.append("install_started", &fields);

    let staging = ctx.vendor_dir.join(format!(
        ".{}.{}{STAGING_SUFFIX}",
        ctx.version,
        Uuid::new_v4().simple()
    ));
    let result = attempt(ctx, &staging, cancel, &mut progress).await;

    // The staging folder is gone after every outcome: published (renamed away) or removed here.
    let doomed = staging.clone();
    let _ = tokio::task::spawn_blocking(move || {
        if doomed.exists() {
            let _ = fs::remove_dir_all(doomed);
        }
    })
    .await;
    match &result {
        Ok(_) => ctx.record.append("install_finished", &fields),
        Err(InstallError::Cancelled) => ctx.record.append("install_cancelled", &fields),
        Err(error) => ctx.record.append(
            "install_failed",
            &[
                fields[0],
                fields[1],
                ("code", error.code().trim_start_matches("cli_tools.")),
            ],
        ),
    }
    result
}

async fn attempt<F>(
    ctx: &InstallContext,
    staging: &Path,
    cancel: &CancellationToken,
    progress: &mut F,
) -> Result<Installation, InstallError>
where
    F: FnMut(Progress) + Send,
{
    let relative = ctx
        .vendor
        .executable_for(ctx.platform)
        .ok_or(InstallError::UnsupportedPlatform)?;
    let vendor_dir = ctx.vendor_dir.clone();
    let _lock = tokio::task::spawn_blocking(move || {
        fs::create_dir_all(&vendor_dir).map_err(|e| io_error("create the tool folder", e))?;
        lock(&vendor_dir)
    })
    .await
    .map_err(|e| io_error("take the install lock", e))??;
    check_cancelled(cancel)?;

    let needed = ctx
        .artifact
        .size
        .saturating_add(ctx.artifact.unpacked_size.unwrap_or(0));
    let (vendor_dir, staging_dir) = (ctx.vendor_dir.clone(), staging.to_path_buf());
    tokio::task::spawn_blocking(move || {
        if let Some(free) = download_check::free_bytes(&vendor_dir) {
            if !download_check::fits(Some(needed), Some(free)) {
                return Err(InstallError::NoSpace { needed, free });
            }
        }
        fs::create_dir(&staging_dir).map_err(|e| io_error("create the staging folder", e))
    })
    .await
    .map_err(|e| io_error("create the staging folder", e))??;
    let executable = staging.join(relative);
    let downloaded = match ctx.artifact.kind {
        ArtifactKind::File => executable.clone(),
        ArtifactKind::TarGz | ArtifactKind::Zip => staging.join(DOWNLOAD_FILE),
    };

    download_artifact(ctx, &downloaded, cancel, progress).await?;

    progress(Progress {
        phase: Phase::Verifying,
        bytes_done: 0,
        bytes_total: 0,
    });
    let (sha256, size) = verify(&downloaded, &ctx.artifact).await?;
    check_cancelled(cancel)?;

    progress(Progress {
        phase: Phase::Unpacking,
        bytes_done: 0,
        bytes_total: 0,
    });
    unpack(ctx, &downloaded, staging, &executable, cancel).await?;
    if let Some(proof) = &ctx.artifact.proof {
        verify_program(staging, &executable, proof).await?;
    }
    if let Some(expected) = &ctx.vendor.layout {
        layout::check(staging, expected)?;
    }

    let (walk_root, walk_executable) = (staging.to_path_buf(), executable.clone());
    let (executable_size, installed_files) =
        tokio::task::spawn_blocking(move || list_installed(&walk_root, &walk_executable))
            .await
            .map_err(|e| io_error("list installed files", e))??;

    // A bundle covers only the executable. Do not publish or load unsigned
    // sibling files supplied by the archive alongside that program.
    if let Some(proof) = &ctx.artifact.proof {
        if installed_files.len() != 2
            || installed_files
                .iter()
                .any(|file| file.path != proof.bundle && staging.join(&file.path) != executable)
        {
            return Err(InstallError::SignatureInvalid);
        }
    }
    start_check(ctx, &executable, cancel).await?;
    check_cancelled(cancel)?;

    progress(Progress {
        phase: Phase::Publishing,
        bytes_done: 0,
        bytes_total: 0,
    });
    let marker = InstallMarker::new(
        &ctx.vendor.vendor,
        &ctx.version,
        ctx.platform,
        &sha256,
        size,
        executable_size,
        installed_files,
    );
    let marker_dir = staging.to_path_buf();
    tokio::task::spawn_blocking(move || marker.write(&marker_dir))
        .await
        .map_err(|e| io_error("write the install marker", e))?
        .map_err(|e| io_error("write the install marker", e))?;
    publish(ctx, staging).await
}

/// The size of the program `executable` and every regular file below `staging`; refuses a package
/// without its program or with anything but folders and regular files.
fn list_installed(
    staging: &Path,
    executable: &Path,
) -> Result<(u64, Vec<InstalledFile>), InstallError> {
    let executable_size = fs::metadata(executable)
        .ok()
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .ok_or_else(|| InstallError::UnpackRefused {
            reason: "the package does not hold its program".into(),
        })?;

    let mut directories = vec![staging.to_path_buf()];
    let mut installed_files = Vec::new();
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory).map_err(|e| io_error("list installed files", e))? {
            let entry = entry.map_err(|e| io_error("list installed files", e))?;
            let kind = entry
                .file_type()
                .map_err(|e| io_error("inspect an installed file", e))?;
            if kind.is_dir() {
                directories.push(entry.path());
            } else if kind.is_file() {
                let relative = entry
                    .path()
                    .strip_prefix(staging)
                    .map_err(|e| io_error("name an installed file", e))?
                    .to_string_lossy()
                    .replace('\\', "/");
                installed_files.push(InstalledFile {
                    path: relative,
                    size: entry
                        .metadata()
                        .map_err(|e| io_error("inspect an installed file", e))?
                        .len(),
                });
            } else {
                return Err(InstallError::UnpackRefused {
                    reason: "the package contains a non-regular file".into(),
                });
            }
        }
    }

    Ok((executable_size, installed_files))
}

fn check_cancelled(cancel: &CancellationToken) -> Result<(), InstallError> {
    if cancel.is_cancelled() {
        Err(InstallError::Cancelled)
    } else {
        Ok(())
    }
}

/// Publishes staging with one rename and retains any displaced installation until validation.
async fn publish(ctx: &InstallContext, staging: &Path) -> Result<Installation, InstallError> {
    let target = ctx.vendor_dir.join(&ctx.version);
    let aside = ctx.vendor_dir.join(format!(
        ".{}.{}{BACKUP_SUFFIX}",
        ctx.version,
        Uuid::new_v4().simple()
    ));
    let staging = staging.to_path_buf();
    let (vendor_dir, vendor, platform, version) = (
        ctx.vendor_dir.clone(),
        Arc::clone(&ctx.vendor),
        ctx.platform,
        ctx.version.clone(),
    );
    tokio::task::spawn_blocking(move || -> Result<Installation, InstallError> {
        // Held over the whole publication, so no pruning sees the version before it is chosen.
        let _guard = selection::guard();
        let had = target.exists();
        if had {
            fs::rename(&target, &aside).map_err(|e| io_error("publish the installation", e))?;
        }
        if let Err(error) = fs::rename(&staging, &target) {
            if had {
                let _ = fs::rename(&aside, &target);
            }
            return Err(io_error("publish the installation", error));
        }
        let published = installed::scan(&vendor_dir, &vendor, Some(platform))
            .into_iter()
            .find_map(|found| match found {
                Found::Usable(installation) if installation.version == version => {
                    Some(*installation)
                }
                _ => None,
            })
            .ok_or_else(|| InstallError::Io {
                reason: "the published installation is not usable".into(),
            })
            // The installed version is the chosen one from now on (spec 122 FR-016).
            .and_then(|installation| {
                selection::choose(&vendor_dir, &version)
                    .map_err(|e| io_error("keep the chosen version", e))?;
                Ok(installation)
            });
        match &published {
            Ok(_) if had => {
                let _ = fs::remove_dir_all(&aside);
            }
            Ok(_) => {}
            Err(_) => {
                let _ = fs::remove_dir_all(&target);
                if had {
                    let _ = fs::rename(&aside, &target);
                }
            }
        }
        published
    })
    .await
    .map_err(|e| io_error("publish the installation", e))?
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
