//! The vault's adapters for the ports of haex-brain (haex-brain T067, its
//! `contracts/host-ports.md`) and the `Env` of `brain-kb` built from them. They translate calls and
//! decide nothing; the decisions stay in the crates.
//!
//! - `BlobPort`: [`VaultBlobs`], the files of full copies (FR-096) in the vault's `brain/` folder,
//!   one file per sha256. It writes files only: `brain-store` records where a file lies
//!   (`blob_location_no_sync`) when a full copy is made and when it is removed.
//! - `PdfTextPort`: [`VaultPdfText`] over the brain's PDF entry point (T064).
//! - `FetchPort`: `brain_sources::fetch::NativeFetch`, the same reqwest 0.13 over rustls as the rest
//!   of the vault, with its rate limit per host, no redirects and a size limit; a repository file at
//!   an exact commit comes through its remote git fetch (T063o), since the vault has no git client.
//! - `ClockPort`: [`SystemClock`].
//! - `PermitPort`: `brain_sources::permit::SettingsPermit` over the vault-wide settings (T069); the
//!   project of FR-028 is the vault.
//!
//! `Env.device` is this device's registered `vault_device_uuid`, which every device-scoped write of
//! `brain-store` needs in `known_devices`.

use std::io::ErrorKind;
use std::path::PathBuf;

use brain_core::credibility::Rules;
use brain_core::error::{BrainError, PortError};
use brain_core::freshness::FreshnessPolicy;
use brain_core::ids::BlobId;
use brain_core::lang::Vocabulary;
use brain_core::ports::{BlobPort, ClockPort, PdfText, PdfTextPort, PortResult, Timestamp};
use brain_core::settings::Settings;
use brain_kb::Env;
use brain_sources::fetch::{AccessRules, NativeFetch};
use brain_sources::permit::SettingsPermit;
use tauri::{AppHandle, Runtime};
use uuid::Uuid;

use super::settings;
use crate::device::commands::resolve_vault_device_uuid;
use crate::error::HaexError;
use crate::files::extract::pdf::{brain_text, BrainPdfError};
use crate::instances::paths::vault_paths;
use crate::instances::vault_paths::VaultPaths;
use crate::passwords::reveal::unix_now;
use crate::vault_gate::VaultDb;

#[cfg(test)]
#[path = "ports_tests.rs"]
mod tests;

/// The files of full copies of one vault on this device. The folder is created with the first
/// file, so a vault without a full copy has none.
#[derive(Debug, Clone)]
pub struct VaultBlobs {
    dir: PathBuf,
}

fn blob_failed(error: std::io::Error) -> PortError {
    PortError::Failed {
        port: "BlobPort",
        detail: error.to_string(),
    }
}

fn blob_not_found(id: &BlobId) -> PortError {
    PortError::NotFound {
        port: "BlobPort",
        what: id.to_string(),
    }
}

impl VaultBlobs {
    /// The full copies of the vault `vault`.
    pub fn new(paths: &VaultPaths, vault: &str) -> Self {
        Self {
            dir: paths.brain(vault),
        }
    }

    fn path(&self, id: &BlobId) -> PathBuf {
        self.dir.join(id.as_str())
    }

    fn staging_dir(&self) -> PathBuf {
        self.dir.join(".staging")
    }

    fn clear_staging(&self) -> std::io::Result<()> {
        match std::fs::remove_dir_all(self.staging_dir()) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
}

impl BlobPort for VaultBlobs {
    fn put(&self, bytes: &[u8]) -> PortResult<BlobId> {
        let id = BlobId::of(bytes);
        let path = self.path(&id);
        if path.is_file() && std::fs::read(&path).map_err(blob_failed)? == bytes {
            return Ok(id);
        }
        std::fs::create_dir_all(&self.dir).map_err(blob_failed)?;
        // Isolated staging files can be reconciled on the next open after a process interruption.
        let staging = self.staging_dir();
        std::fs::create_dir_all(&staging).map_err(blob_failed)?;
        let partial = staging.join(Uuid::new_v4().to_string());
        if let Err(error) = std::fs::write(&partial, bytes) {
            let _ = std::fs::remove_file(&partial);
            return Err(blob_failed(error));
        }
        // Same filesystem: a file under its hash is always complete.
        std::fs::rename(&partial, &path).map_err(|error| {
            let _ = std::fs::remove_file(&partial);
            blob_failed(error)
        })?;
        Ok(id)
    }

    fn get(&self, id: &BlobId) -> PortResult<Vec<u8>> {
        std::fs::read(self.path(id)).map_err(|error| match error.kind() {
            ErrorKind::NotFound => blob_not_found(id),
            _ => blob_failed(error),
        })
    }

    fn exists(&self, id: &BlobId) -> PortResult<bool> {
        match std::fs::metadata(self.path(id)) {
            Ok(metadata) => Ok(metadata.is_file()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(blob_failed(error)),
        }
    }

    fn delete(&self, id: &BlobId) -> PortResult<()> {
        std::fs::remove_file(self.path(id)).map_err(|error| match error.kind() {
            ErrorKind::NotFound => blob_not_found(id),
            _ => blob_failed(error),
        })
    }
}

/// The text of a PDF through [`brain_text`]: the whole text, its page starts and the extractor
/// version the brain CLI records too. A file over the brain's limit is a failed extraction.
#[derive(Debug, Clone, Copy, Default)]
pub struct VaultPdfText;

impl PdfTextPort for VaultPdfText {
    fn extract(&self, bytes: &[u8]) -> PortResult<PdfText> {
        brain_text(bytes).map_err(|error| match error {
            BrainPdfError::Extraction(error) => error,
            too_large @ BrainPdfError::TooLarge { .. } => PortError::Failed {
                port: "PdfTextPort",
                detail: too_large.to_string(),
            },
        })
    }
}

/// The system clock in whole seconds.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl ClockPort for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_unix_seconds(i64::try_from(unix_now()).unwrap_or(i64::MAX))
    }
}

/// Everything `brain-kb` needs from the vault besides the database, so that a caller can borrow
/// the connection next to the [`Env`].
pub struct Ports {
    settings: Settings,
    device: String,
    vocabulary: Vocabulary,
    freshness: FreshnessPolicy,
    rules: Rules,
    permit: SettingsPermit,
    fetch: NativeFetch<SystemClock>,
    pdf: VaultPdfText,
    blobs: VaultBlobs,
    clock: SystemClock,
}

/// Why the ports of a vault could not be built.
#[derive(Debug, thiserror::Error)]
pub enum PortsError {
    #[error(transparent)]
    Vault(#[from] HaexError),
    #[error(transparent)]
    Brain(#[from] BrainError),
}

impl Ports {
    /// The ports of the vault `vault` for the device `device`. Runs outside the async runtime: the
    /// fetch port is reqwest's blocking client, which refuses to start on a runtime thread.
    pub fn new(
        paths: &VaultPaths,
        vault: &str,
        settings: Settings,
        device: Uuid,
    ) -> Result<Self, BrainError> {
        let blobs = VaultBlobs::new(paths, vault);
        blobs.clear_staging().map_err(|error| {
            BrainError::Port(PortError::Failed {
                port: "BlobPort",
                detail: format!("could not clear staging files: {error}"),
            })
        })?;
        Ok(Self {
            permit: SettingsPermit::new(&settings),
            settings,
            device: device.to_string(),
            vocabulary: Vocabulary::builtin()?,
            freshness: FreshnessPolicy::builtin()?,
            rules: Rules::builtin()?,
            fetch: NativeFetch::new(AccessRules::default(), SystemClock)?,
            pdf: VaultPdfText,
            blobs,
            clock: SystemClock,
        })
    }

    pub fn env(&self) -> Env<'_> {
        Env {
            permit: &self.permit,
            fetch: &self.fetch,
            pdf: &self.pdf,
            blobs: &self.blobs,
            clock: &self.clock,
            settings: &self.settings,
            vocabulary: &self.vocabulary,
            freshness: &self.freshness,
            rules: &self.rules,
            device: &self.device,
        }
    }
}

/// The ports of the open vault `vault` on this device: its knowledge-base settings as they count
/// and this device's registered `vault_device_uuid`.
pub async fn open<R: Runtime>(
    app: &AppHandle<R>,
    db: &VaultDb,
    vault: &str,
) -> Result<Ports, PortsError> {
    let device = resolve_vault_device_uuid(app, db).await?;
    let settings = settings::load(db).await?;
    let paths = vault_paths(app)?;
    let vault = vault.to_owned();
    let ports =
        tauri::async_runtime::spawn_blocking(move || Ports::new(&paths, &vault, settings, device))
            .await
            .map_err(|error| HaexError::Io {
                reason: format!("knowledge-base ports join: {error}"),
            })??;
    Ok(ports)
}
