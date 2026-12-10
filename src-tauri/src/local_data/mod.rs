//! The data that stays on this device (spec 112, research R1-R3, data-model.md).
//!
//! A kind is a group of device-local data a person can understand: tables whose name ends in
//! `_no_sync` (ADR 0001) and folders next to the vault. [`registry`] says which table belongs to which
//! kind and whether a person may clear it; [`folders`] resolves every folder the app keeps in one
//! place; [`scan`] measures them; [`clear`] is the guard every deletion goes through, which refuses a
//! protected kind before anything else runs. The default is protected: a kind is clearable only when
//! its loss can be said in one plain sentence (research R3).

pub mod barrier;
pub mod clear;
pub mod clear_all;
pub mod clear_folders;
pub mod clear_tables;
pub mod commands;
pub mod folders;
pub mod overview;
pub mod owner;
pub mod recover;
pub mod registry;
pub mod report;
pub mod scan;

use std::fmt;

use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

/// Whether a person may delete a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "LocalDataClass"
)]
pub enum Class {
    /// The person may delete it; the confirmation names what is lost or redone.
    Clearable,
    /// The app offers no way to delete it; a reason is shown.
    Protected,
}

/// Whose data a kind is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "LocalDataScope"
)]
pub enum Scope {
    /// This vault on this device.
    Vault,
    /// Every vault of this installation (downloaded models, caches).
    Shared,
}

/// The stable id of a kind: the key of its texts and of the commands.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct KindId(String);

/// The prefix of the id of an extension's kind.
const EXTENSION_DATA: &str = "extension-data:";

impl KindId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The kind that holds the device-local tables of one extension.
    pub fn extension_data(extension_id: Uuid) -> Self {
        Self(format!("{EXTENSION_DATA}{extension_id}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The extension of an `extension-data:<id>` kind; `None` for any other id or a malformed one.
    pub fn extension_id(&self) -> Option<Uuid> {
        self.0
            .strip_prefix(EXTENSION_DATA)
            .and_then(|id| Uuid::parse_str(id).ok())
    }
}

impl fmt::Display for KindId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
#[path = "clear_all_tests.rs"]
mod clear_all_tests;
#[cfg(test)]
#[path = "clear_flow_tests.rs"]
mod clear_flow_tests;
#[cfg(test)]
#[path = "clear_folders_tests.rs"]
mod clear_folders_tests;
#[cfg(test)]
#[path = "clear_tests.rs"]
mod clear_tests;
#[cfg(test)]
#[path = "commands_tests.rs"]
mod commands_tests;
#[cfg(test)]
#[path = "copy_tests.rs"]
mod copy_tests;
#[cfg(test)]
#[path = "folders_tests.rs"]
mod folders_tests;
#[cfg(test)]
#[path = "list_tests.rs"]
mod list_tests;
#[cfg(test)]
#[path = "scan_tests.rs"]
mod scan_tests;
