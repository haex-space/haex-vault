//! The permissions the system gives or refuses HaexVault (spec 127, FR-009 to FR-013; the local
//! network comes from spec 106, FR-020 to FR-024).
//!
//! One list for the onboarding, the settings and everything that asks when it first needs one. Only
//! Android has them, and which ones depends on its version. The system is asked each time and no
//! answer is stored, because the person can change it in the system's settings at any moment.

pub mod commands;
mod log_word;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Runtime};
use tauri_plugin_haex_android::{HaexAndroidExt, Permission, PermissionState};
use ts_rs::TS;

pub use log_word::{install, local_network_word};

/// A permission of the system that HaexVault can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum SystemPermission {
    LocalNetwork,
    Notifications,
    Camera,
    AllFiles,
    Microphone,
    Contacts,
}

impl SystemPermission {
    pub const ALL: [Self; 6] = [
        Self::LocalNetwork,
        Self::Notifications,
        Self::Camera,
        Self::AllFiles,
        Self::Microphone,
        Self::Contacts,
    ];

    /// The runtime permission of the plugin; for `AllFiles` the one that stands in before Android 11.
    fn runtime(self) -> Permission {
        match self {
            Self::LocalNetwork => Permission::LocalNetwork,
            Self::Notifications => Permission::Notifications,
            Self::Camera => Permission::Camera,
            Self::AllFiles => Permission::Storage,
            Self::Microphone => Permission::Microphone,
            Self::Contacts => Permission::Contacts,
        }
    }
}

/// What the system says about a permission right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum SystemPermissionState {
    Granted,
    /// Never answered.
    Undecided,
    /// Refused once; the system would ask again.
    Refused,
    /// Refused for good: only the system's settings change it.
    Denied,
    /// The state could not be read; the log has the reason.
    Unknown,
}

impl From<PermissionState> for SystemPermissionState {
    fn from(state: PermissionState) -> Self {
        match state {
            PermissionState::Granted => Self::Granted,
            PermissionState::Prompt => Self::Undecided,
            PermissionState::PromptWithRationale => Self::Refused,
            PermissionState::Denied => Self::Denied,
        }
    }
}

/// A permission this system has, with its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct SystemPermissionEntry {
    pub permission: SystemPermission,
    pub state: SystemPermissionState,
}

type Answer<T> = std::result::Result<T, String>;

/// What the plugin can say about the permissions; the tests stand in for the phone.
trait System {
    fn known(&self, permission: SystemPermission) -> Answer<bool>;
    fn check(&self, permission: SystemPermission) -> Answer<PermissionState>;
    fn request(&self, permission: SystemPermission) -> Answer<PermissionState>;
}

impl<R: Runtime> System for AppHandle<R> {
    fn known(&self, permission: SystemPermission) -> Answer<bool> {
        self.haex_android().permission_known(permission.runtime())
    }

    fn check(&self, permission: SystemPermission) -> Answer<PermissionState> {
        match permission {
            SystemPermission::AllFiles => self.haex_android().all_files_state(),
            other => self.haex_android().check_permission(other.runtime()),
        }
    }

    fn request(&self, permission: SystemPermission) -> Answer<PermissionState> {
        match permission {
            SystemPermission::AllFiles => {
                self.haex_android().request_all_files_access()?;
                self.haex_android().all_files_state()
            }
            other => self.haex_android().request_permission(other.runtime()),
        }
    }
}

/// The state without asking; `None` where the system has no such permission.
fn state(
    system: &impl System,
    permission: SystemPermission,
) -> Answer<Option<SystemPermissionState>> {
    if !system.known(permission)? {
        return Ok(None);
    }
    system.check(permission).map(|state| Some(state.into()))
}

/// Every permission this system has. One whose state cannot be read is listed as `Unknown`, so a
/// failure neither hides the others nor looks like a permission the system does not have.
fn list(system: &impl System) -> Vec<SystemPermissionEntry> {
    SystemPermission::ALL
        .into_iter()
        .filter_map(|permission| {
            let state = state(system, permission).unwrap_or_else(|reason| {
                log::warn!("system permission {permission:?}: {reason}");
                Some(SystemPermissionState::Unknown)
            })?;
            Some(SystemPermissionEntry { permission, state })
        })
        .collect()
}

/// Asks the person where the system still would; blocks until they answer.
fn request(
    system: &impl System,
    permission: SystemPermission,
) -> Answer<Option<SystemPermissionState>> {
    match state(system, permission)? {
        Some(SystemPermissionState::Undecided | SystemPermissionState::Refused) => {
            system.request(permission).map(|state| Some(state.into()))
        }
        settled => Ok(settled),
    }
}

#[cfg(test)]
mod tests;
