//! How far an agent reaches into the address book, a storage or a folder, and the contacts rights group built on that level.

use crate::files::permissions::AgentFileStatus;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// How far an agent reaches into the address book, a storage or an encrypted folder (spec 051
/// FR-030, spec 044 FR-031).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum AccessLevel {
    Read,
    ReadWrite,
    /// The user's refusal: for contacts it hides a group from a grant for all contacts, and for all
    /// contacts it takes everything away.
    Denied,
}

impl AccessLevel {
    /// The level of the user's answer to a question; a status that is none of them is a refusal.
    pub fn of(status: AgentFileStatus) -> Self {
        match status {
            AgentFileStatus::Read => Self::Read,
            AgentFileStatus::ReadWrite => Self::ReadWrite,
            _ => Self::Denied,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::ReadWrite => "readWrite",
            Self::Denied => "denied",
        }
    }

    /// An unknown level is a refusal: skipping it would give more than the user set.
    pub fn parse(value: &str) -> Self {
        match value {
            "read" => Self::Read,
            "readWrite" => Self::ReadWrite,
            _ => Self::Denied,
        }
    }

    pub fn status(self) -> AgentFileStatus {
        match self {
            Self::Read => AgentFileStatus::Read,
            Self::ReadWrite => AgentFileStatus::ReadWrite,
            Self::Denied => AgentFileStatus::Denied,
        }
    }
}

/// The group `contacts` of a profile: a level for all contacts and levels for single groups of the
/// address book (spec 083 FR-032). Without an entry the agent is asked at its first access.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct ContactsRights {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub all: Option<AccessLevel>,
    /// By the id of the contact group.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, AccessLevel>>", optional)]
    pub groups: BTreeMap<String, AccessLevel>,
}

impl ContactsRights {
    pub fn is_empty(&self) -> bool {
        self.all.is_none() && self.groups.is_empty()
    }

    /// The entries as the address book's checks read them: target `*` or `group:<id>`, and status.
    pub fn rows(&self) -> Vec<(String, AgentFileStatus)> {
        self.all
            .iter()
            .map(|level| ("*".to_owned(), level.status()))
            .chain(
                self.groups
                    .iter()
                    .map(|(id, level)| (format!("group:{id}"), level.status())),
            )
            .collect()
    }
}
