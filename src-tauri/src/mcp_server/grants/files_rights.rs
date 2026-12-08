//! The rights group for files: the right per encrypted folder, the grants of storages and the grants the file checks read.

use super::AccessLevel;
use crate::files::access::{AgentGrants, DeviceGrant, FolderGrant, Locality, StorageGrant};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// The right for one encrypted folder: how far, and whether cloud models reach it too (spec 048
/// FR-030a).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct FolderRight {
    pub level: AccessLevel,
    /// Cloud models reach the folder too; without it only models on this device do.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub cloud: bool,
}

/// The group `files` of a profile (spec 083 FR-033; specs 044, 048, 056, 061): the files of this
/// device, storages, encrypted folders, and managing file shares and sync rules. Files of the
/// device are always this device's, whichever device the profile is read on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct FilesRights {
    /// "Dateien des Geräts".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub device: bool,
    /// By storage id (another own device or a received share counts as one).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, AccessLevel>>", optional)]
    pub storages: BTreeMap<String, AccessLevel>,
    /// By `<storage id>/<folder id>`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, FolderRight>>", optional)]
    pub folders: BTreeMap<String, FolderRight>,
    /// "Dateifreigaben verwalten" (spec 056 FR-045).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub file_shares: bool,
    /// "Sync-Regeln verwalten" (spec 061 FR-035).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub sync_rules: bool,
}

pub(super) fn storage_grant(level: AccessLevel) -> StorageGrant {
    match level {
        AccessLevel::Read => StorageGrant::Read,
        AccessLevel::ReadWrite => StorageGrant::ReadWrite,
        AccessLevel::Denied => StorageGrant::Denied,
    }
}

impl FilesRights {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The grants the file checks read ([`crate::files::access::check`]). The profile is the only
    /// authority: the device is granted or not, for the chat's agent as for any other.
    pub fn grants(&self) -> AgentGrants {
        AgentGrants {
            device: Some(if self.device {
                DeviceGrant::Granted
            } else {
                DeviceGrant::Denied
            }),
            storages: self
                .storages
                .iter()
                .map(|(id, level)| (id.clone(), storage_grant(*level)))
                .collect(),
            folders: self
                .folders
                .iter()
                .map(|(target, right)| {
                    (
                        target.clone(),
                        FolderGrant {
                            grant: storage_grant(right.level),
                            reach: if right.cloud {
                                Locality::Cloud
                            } else {
                                Locality::Local
                            },
                        },
                    )
                })
                .collect(),
            file_shares: self.file_shares,
            sync_rules: self.sync_rules,
            profile: None,
        }
    }
}
