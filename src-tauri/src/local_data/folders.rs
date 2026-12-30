//! Every folder the app keeps beside the vault, resolved in one place (spec 112 R2, R10).
//!
//! A folder is a variant of [`LocalFolder`]; the match that gives it a kind is exhaustive, so a variant
//! added without a kind does not compile. What lies in the managed roots but in no variant is the kind
//! "other files" (protected), so nothing unknown is deleted and the sizes add up.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime};

use super::registry::kind_def;
use super::{KindId, Scope};
use crate::agent_host::host::store::FOLDER as AGENT_HOST_FOLDER;
use crate::chat::pasted_attachments::STAGING_FOLDER;
use crate::files::thumbnails::CACHE_FOLDER;
use crate::identity::installation_id_path;
use crate::instances::onboarding::DONE_MARK;
use crate::instances::vault_paths::VaultPaths;
use crate::models::paths::MODELS_DIRECTORY;
use crate::shared_files::DIRECTORY as SHARED_FILES_DIRECTORY;

/// The folder under the cache folder where the diagnostic log's share copy is made (Android).
pub const LOG_SNAPSHOT_FOLDER: &str = "diagnostic-log";
/// The folder under the cache folder for the icons of notifications.
pub const NOTIFICATION_ICONS_FOLDER: &str = "notification-icons";
/// The folder under the cache folder for the files an extension's dialog hands over.
pub const EXTENSION_FILES_FOLDER: &str = "extension-files";
/// The folder under the cache folder for the files a self-test run makes (spec 111).
pub const SELF_TEST_SCRATCH_FOLDER: &str = "selftest";
/// The folder in the vault's folder for the reports a self-test run saved (spec 111).
pub const SELF_TEST_REPORTS_FOLDER: &str = "selftest";

/// The app's cache folder, the one place that asks the platform for it.
fn cache_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, crate::error::HaexError> {
    app.path()
        .app_cache_dir()
        .map_err(|e| crate::error::HaexError::PathResolution {
            reason: format!("resolve app_cache_dir: {e}"),
        })
}

/// The file that holds this installation's id, the one place the commands ask for it.
pub fn installation_id_file<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<PathBuf, crate::error::HaexError> {
    Ok(installation_id_path(
        &crate::instances::paths::get_app_local_data(app)?,
    ))
}

/// The directories the folders hang off.
#[derive(Debug, Clone)]
pub struct Roots {
    /// `<AppLocalData>`: the vaults, the models, the installation id.
    pub vaults: VaultPaths,
    /// The app's cache folder.
    pub app_cache: PathBuf,
    /// The name of the open vault, `None` while none is open.
    pub vault: Option<String>,
}

impl Roots {
    /// The roots of this installation and of the open vault `vault_name` (`None` for none).
    pub fn from_app<R: Runtime>(
        app: &AppHandle<R>,
        vault_name: Option<&str>,
    ) -> Result<Self, crate::error::HaexError> {
        Ok(Self {
            vaults: crate::instances::paths::vault_paths(app)?,
            app_cache: cache_dir(app)?,
            vault: vault_name.map(str::to_owned),
        })
    }
}

/// A folder (or file) that the app keeps and that belongs to a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocalFolder {
    /// `<vault>/logs/`: the diagnostic log (spec 098).
    VaultLogs,
    /// `<AppLocalData>/models/`: downloaded and imported models, shared by all vaults.
    Models,
    /// Thumbnails of files.
    Thumbnails,
    /// Pasted attachments that are not sent yet.
    PastedAttachments,
    /// The icons of notifications.
    NotificationIcons,
    /// Files pending in Android's share window.
    SharedFilesScratch,
    /// The copy of the log made for the share sheet.
    LogSnapshot,
    /// The files an extension's dialog hands over.
    ExtensionFileScratch,
    /// The files a self-test run makes (spec 111).
    SelfTestScratch,
    /// The reports a self-test run saved (spec 111).
    SelfTestReports,
    /// `<AppLocalData>/installation id`: the identity of this device to its own vaults.
    InstallationId,
    /// `<AppLocalData>/onboarding-done`: this device has had the onboarding (spec 127).
    OnboardingDone,
    /// `<AppLocalData>/agent-host/`: the store of the remote agent host (spec 114).
    AgentHost,
}

impl LocalFolder {
    /// Every folder, in the order of data-model.md.
    pub const ALL: [Self; 13] = [
        Self::VaultLogs,
        Self::Models,
        Self::Thumbnails,
        Self::PastedAttachments,
        Self::NotificationIcons,
        Self::SharedFilesScratch,
        Self::LogSnapshot,
        Self::ExtensionFileScratch,
        Self::SelfTestScratch,
        Self::SelfTestReports,
        Self::InstallationId,
        Self::OnboardingDone,
        Self::AgentHost,
    ];

    /// The kind this folder belongs to. Exhaustive: a new variant needs a kind to compile.
    pub const fn kind_id(self) -> &'static str {
        match self {
            Self::VaultLogs => "diagnostic-log",
            Self::Models => "models",
            Self::Thumbnails
            | Self::NotificationIcons
            | Self::LogSnapshot
            | Self::ExtensionFileScratch => "cache",
            Self::PastedAttachments => "pending-attachments",
            Self::SharedFilesScratch => "pending-shared-files",
            // Scratch files live in the shared cache and are not part of the vault-local reports.
            Self::SelfTestScratch => "cache",
            Self::SelfTestReports => "self-test",
            Self::InstallationId | Self::OnboardingDone => "installation",
            Self::AgentHost => "agent-host",
        }
    }

    pub fn kind(self) -> KindId {
        KindId::new(self.kind_id())
    }

    /// Whose data the folder is, from its kind.
    pub fn scope(self) -> Scope {
        kind_def(self.kind_id()).map_or(Scope::Shared, |def| def.scope)
    }

    /// The name under the app's cache folder, `None` for a folder that lives elsewhere.
    const fn cache_name(self) -> Option<&'static str> {
        match self {
            Self::Thumbnails => Some(CACHE_FOLDER),
            Self::PastedAttachments => Some(STAGING_FOLDER),
            Self::NotificationIcons => Some(NOTIFICATION_ICONS_FOLDER),
            Self::SharedFilesScratch => Some(SHARED_FILES_DIRECTORY),
            Self::LogSnapshot => Some(LOG_SNAPSHOT_FOLDER),
            Self::ExtensionFileScratch => Some(EXTENSION_FILES_FOLDER),
            Self::SelfTestScratch => Some(SELF_TEST_SCRATCH_FOLDER),
            Self::VaultLogs
            | Self::SelfTestReports
            | Self::Models
            | Self::InstallationId
            | Self::OnboardingDone
            | Self::AgentHost => None,
        }
    }

    /// Where a folder under the cache folder is, for a caller that has the app but no vault.
    /// Fails for a folder that does not live in the cache.
    pub fn in_cache<R: Runtime>(
        self,
        app: &AppHandle<R>,
    ) -> Result<PathBuf, crate::error::HaexError> {
        let name = self
            .cache_name()
            .ok_or_else(|| crate::error::HaexError::PathResolution {
                reason: format!("{self:?} is not under the cache folder"),
            })?;
        Ok(cache_dir(app)?.join(name))
    }

    /// Where the folder is, `None` for a folder of the open vault while no vault is open.
    pub fn path(self, roots: &Roots) -> Option<PathBuf> {
        if let Some(name) = self.cache_name() {
            return Some(roots.app_cache.join(name));
        }
        match self {
            Self::VaultLogs => roots
                .vault
                .as_deref()
                .map(|name| roots.vaults.logs_dir(name)),
            Self::SelfTestReports => roots
                .vault
                .as_deref()
                .map(|name| roots.vaults.subfolder(name, SELF_TEST_REPORTS_FOLDER)),
            Self::Models => Some(roots.vaults.root().join(MODELS_DIRECTORY)),
            Self::InstallationId => Some(installation_id_path(roots.vaults.root())),
            Self::OnboardingDone => Some(roots.vaults.root().join(DONE_MARK)),
            Self::AgentHost => Some(roots.vaults.root().join(AGENT_HOST_FOLDER)),
            // Under the cache folder: answered by `cache_name` above.
            Self::Thumbnails
            | Self::PastedAttachments
            | Self::NotificationIcons
            | Self::SharedFilesScratch
            | Self::LogSnapshot
            | Self::ExtensionFileScratch
            | Self::SelfTestScratch => None,
        }
    }
}
