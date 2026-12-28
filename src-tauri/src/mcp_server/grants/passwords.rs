//! The rights group for the password manager: what an agent may do with the entries and the one grant the password manager checks.

use std::collections::BTreeSet;

use crate::passwords::access::{
    Grant as PasswordGrant, GrantAction as PasswordAction, Scope as PasswordScope,
};
use crate::passwords::ids::fold;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The scopes of the group `passwords`: the search and the single secret.
pub const PASSWORD_SCOPES: [&str; 2] = ["passwords.read", "passwords.secret"];

/// What the group `passwords` lets an agent do with the entries in its tags (034 FR-028).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum PasswordLevel {
    Read,
    /// Takes effect once agents get writing password actions (research R13).
    ReadWrite,
}

impl PasswordLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::ReadWrite => "read_write",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "read_write" => Some(Self::ReadWrite),
            _ => None,
        }
    }
}

/// The rights group `passwords` (data-model.md). Present means on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct PasswordRights {
    pub level: PasswordLevel,
    /// The tag names whose entries it reaches; `None` reaches every entry.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// The tag a new entry of the agent gets (spec 065 FR-036, like a browser extension's grant in
    /// spec 049 FR-010); with [`PasswordLevel::ReadWrite`] and chosen tags it is one of them.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub default_tag: Option<String>,
}

impl PasswordRights {
    /// What two stored choices have in common (spec 083: two devices can each leave a row): the
    /// lower level and the entries both reach. `None` when no entry is in both. The same for both
    /// orders.
    pub fn intersect(self, other: Self) -> Option<Self> {
        let level = match (self.level, other.level) {
            (PasswordLevel::ReadWrite, PasswordLevel::ReadWrite) => PasswordLevel::ReadWrite,
            _ => PasswordLevel::Read,
        };
        // A tag `*` reaches every entry, like no list at all.
        let listed = |tags: Option<Vec<String>>| {
            tags.filter(|tags| !tags.iter().any(|tag| tag.trim() == "*"))
        };
        let tags = match (listed(self.tags), listed(other.tags)) {
            (None, None) => None,
            (Some(tags), None) | (None, Some(tags)) => Some(tags),
            (Some(mine), Some(theirs)) => {
                let theirs: BTreeSet<String> = theirs.iter().map(|tag| fold(tag)).collect();
                let mut both: Vec<String> = mine
                    .into_iter()
                    .filter(|tag| theirs.contains(&fold(tag)))
                    .collect();
                both.sort_by_key(|tag| (fold(tag), tag.clone()));
                both.dedup_by_key(|tag| fold(tag));
                if both.is_empty() {
                    return None;
                }
                Some(both)
            }
        };
        // New entries get a tag the result reaches.
        let reached = |name: &String| {
            tags.as_ref()
                .is_none_or(|tags| tags.iter().any(|tag| fold(tag) == fold(name)))
        };
        let default_tag = [self.default_tag, other.default_tag]
            .into_iter()
            .flatten()
            .filter(reached)
            .min();
        // Writing within chosen tags needs one of them for new entries (`grants::validate`).
        let default_tag = match (&tags, level) {
            (Some(tags), PasswordLevel::ReadWrite) => default_tag
                .and_then(|default| {
                    tags.iter()
                        .find(|tag| fold(tag) == fold(&default))
                        .cloned()
                })
                .or_else(|| tags.first().cloned()),
            _ => default_tag,
        };
        Some(Self {
            level,
            tags,
            default_tag,
        })
    }

    /// The one grant the password manager checks the agent's calls with, like the approval of a
    /// browser client (spec 049).
    pub fn grants(&self) -> Vec<PasswordGrant> {
        let action = match self.level {
            PasswordLevel::Read => PasswordAction::Read,
            PasswordLevel::ReadWrite => PasswordAction::ReadWrite,
        };
        let scope = match &self.tags {
            None => PasswordScope::All,
            Some(tags) => PasswordScope::tags(tags.iter()),
        };
        vec![PasswordGrant::new(action, scope)]
    }
}
