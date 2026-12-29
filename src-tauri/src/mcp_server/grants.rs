//! What a registered agent may do (spec 021 research R3, FR-008, FR-012 to FR-016). One function
//! decides the tool list and every call, so a tool an agent does not see is also a tool it cannot
//! call. The rights group "haex-vault bedienen" (`operate`) has per scope of the action catalog nothing,
//! reading, or reading and changing; the group `browser` (spec 065) opens the browser tools and
//! names the websites an agent may read or operate; the group `extension` names the extensions
//! whose tools it sees (US4, FR-018). Files and contacts follow the agent's rows in
//! `agent_file_permissions` ([`DataRights`], US5, FR-020), and a native action is offered only when
//! its executor serves external agents. The group `passwords` opens the search of the password
//! manager and the single secret, within its tags (US5, FR-019); the group `commands` opens haex-vault's
//! command tool (`command_tool.rs`). The scope `guardrails` is never a right. A later group adds a
//! field that is off when missing (FR-008).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::adapters::cli_delegate::autonomy::{AutonomyMode, DenyCategory};
use crate::contacts::access::GrantAction;
use crate::contacts::agent::grants_from;
use crate::files::access::{AgentGrants, DeviceGrant, StorageGrant};
use crate::files::permissions::AgentFileStatus;

mod browser;
mod contacts;
mod coverage;
mod desktop;
mod files_rights;
mod passwords;

pub use browser::{BrowserRights, RequestRule, SiteGrant, SiteLevel, BROWSER_SCOPE};
pub use contacts::{AccessLevel, ContactsRights};
pub use coverage::{
    check, check_extension_tool, covers_extension_tool, covers_local, covers_whole_area,
    extension_offers, offers, Reach,
};
pub use desktop::{DesktopLevel, DESKTOP_LOOK_SCOPE, DESKTOP_OPERATE_SCOPE};
pub use files_rights::{FilesRights, FolderRight};
pub use passwords::{PasswordLevel, PasswordRights, PASSWORD_SCOPES};

/// The scopes of the group "haex-vault bedienen" (`src/lib/actions/scopes.ts`): the window manager, the
/// chat and the settings an agent may reach. Files, contacts and passwords are their own groups.
pub const OPERATE_SCOPES: [&str; 8] = [
    "wm.layout",
    "wm.navigation",
    "wm.read",
    "chat.read",
    "chat.write",
    "settings.read",
    "settings.device",
    "settings.models",
];

/// Every profile-managed operate scope. Knowledge scopes are opt-in, so new profiles
/// receive only [`OPERATE_SCOPES`] by default.
pub const PROFILE_OPERATE_SCOPES: [&str; 11] = [
    "wm.layout",
    "wm.navigation",
    "wm.read",
    "chat.read",
    "chat.write",
    "settings.read",
    "settings.device",
    "settings.models",
    "knowledge.read",
    "knowledge.propose",
    "knowledge.user",
];

/// How far an agent may act in one scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum OperateLevel {
    /// Only actions that read.
    Read,
    /// Reading, changing and destroying; the approval mode decides what asks first.
    Write,
}

impl OperateLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            _ => None,
        }
    }
}

pub use super::memory_rights::{MemoryLevel, MEMORY_READ_SCOPE, MEMORY_WRITE_SCOPE};

/// The rights of one agent. A scope that is missing is "nothing"; a group that is missing is off.
/// `grant_rows.rs` stores them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct Rights {
    pub operate: BTreeMap<String, OperateLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub browser: Option<BrowserRights>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub passwords: Option<PasswordRights>,
    /// The extensions whose tools the agent sees (US4); a new extension is not among them.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub extensions: BTreeSet<Uuid>,
    /// "Alle Erweiterungen" (spec 083 plan Q3): every extension while it is on, a new one too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub all_extensions: bool,
    /// "Befehle ausführen": the command tool, where the device has it (US5, FR-012).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub commands: bool,
    /// How an Abo-Agent's own tools run (spec 083 FR-030); a profile without the group asks for
    /// every call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub delegate: Option<DelegateRights>,
    /// What the agent may do with the address book (spec 083 FR-032); no entry asks the user at the
    /// first access, like before.
    #[serde(default, skip_serializing_if = "ContactsRights::is_empty")]
    #[ts(as = "Option<ContactsRights>", optional)]
    pub contacts: ContactsRights,
    /// What the agent may do with files (spec 083 FR-033); the device is off without an entry, a
    /// storage or an encrypted folder asks the user at the first access.
    #[serde(default, skip_serializing_if = "FilesRights::is_empty")]
    #[ts(as = "Option<FilesRights>", optional)]
    pub files: FilesRights,
    /// What the agent reaches of the shared memory (spec 097); external agents never reach it
    /// (FR-020, `registry::load_rights`).
    #[serde(default, skip_serializing_if = "MemoryLevel::is_off")]
    #[ts(as = "Option<MemoryLevel>", optional)]
    pub memory: MemoryLevel,
    /// What the agent may do with the screen, the pointer and the keyboard (spec 126).
    #[serde(default, skip_serializing_if = "DesktopLevel::is_off")]
    #[ts(as = "Option<DesktopLevel>", optional)]
    pub desktop: DesktopLevel,
}

/// How an Abo-Agent's own tools run in the chat, a right of the agent profile of its model (spec 083
/// FR-030; specs 009, 032): the autonomy mode and what the permissive mode still refuses. It says
/// nothing about haex-vault's tools, which the other groups limit. Only the model of an Abo-Agent's
/// provider uses it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct DelegateRights {
    pub autonomy: AutonomyMode,
    /// What `GatedPermissive` still refuses (specs 009).
    #[serde(default)]
    pub deny: BTreeSet<DenyCategory>,
}

impl DelegateRights {
    /// What a model with no such group gets: every tool call asks (spec 009 `Standard`), nothing
    /// is allowed on its own.
    pub fn asking() -> Self {
        Self {
            autonomy: AutonomyMode::Standard,
            deny: BTreeSet::new(),
        }
    }
}

/// What a new agent may do until the user changes it (FR-009): read in every scope of
/// "haex-vault bedienen", nothing else.
pub fn default_rights() -> Rights {
    Rights {
        operate: OPERATE_SCOPES
            .iter()
            .map(|scope| ((*scope).to_owned(), OperateLevel::Read))
            .collect(),
        browser: None,
        passwords: None,
        extensions: BTreeSet::new(),
        all_extensions: false,
        commands: false,
        // The device-wide setting of before spec 083 PR J3 defaulted to "ungated": "Standard" keeps it.
        delegate: Some(DelegateRights {
            autonomy: AutonomyMode::Ungated,
            deny: BTreeSet::new(),
        }),
        contacts: ContactsRights::default(),
        files: FilesRights::default(),
        // Spec 097 FR-006: a personal agent is one that remembers.
        memory: MemoryLevel::ReadWrite,
        // Spec 126 FR-003: nobody reaches the screen until the user says so.
        desktop: DesktopLevel::Off,
    }
}

/// Rights the window sent that haex-vault does not store.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidRights {
    /// `guardrails` or a scope outside "haex-vault bedienen" (FR-016).
    #[error("the scope {0} cannot be granted")]
    Scope(String),
    /// A website over plain http can only be read (spec 065 research R9).
    #[error("{0} is not encrypted and can only be read")]
    PlainSite(String),
    /// A tag scope of the passwords needs at least one tag.
    #[error("a tag scope needs at least one tag")]
    EmptyTags,
    /// Writing within chosen tags needs one of them for new entries.
    #[error("new entries need one of the chosen tags")]
    DefaultTag,
    /// Only a listed website can be blocked (FR-047).
    #[error("the level for all websites cannot be blocked")]
    BlockedAll,
}

/// Refuses a scope no agent may get, the guardrails above all (FR-016).
pub fn validate(rights: &Rights) -> Result<(), InvalidRights> {
    if let Some(scope) = rights
        .operate
        .keys()
        .find(|scope| !PROFILE_OPERATE_SCOPES.contains(&scope.as_str()))
    {
        return Err(InvalidRights::Scope(scope.clone()));
    }
    if rights.passwords.as_ref().is_some_and(|passwords| {
        passwords
            .tags
            .as_ref()
            .is_some_and(|tags| tags.iter().all(|tag| tag.trim().is_empty()))
    }) {
        return Err(InvalidRights::EmptyTags);
    }
    if let Some(PasswordRights {
        level: PasswordLevel::ReadWrite,
        tags: Some(tags),
        default_tag,
    }) = &rights.passwords
    {
        if !default_tag.as_ref().is_some_and(|tag| tags.contains(tag)) {
            return Err(InvalidRights::DefaultTag);
        }
    }
    if rights
        .browser
        .as_ref()
        .is_some_and(|browser| browser.all == Some(SiteLevel::Blocked))
    {
        return Err(InvalidRights::BlockedAll);
    }
    let sites = rights.browser.iter().flat_map(|browser| &browser.sites);
    for (site, grant) in sites {
        if site.is_plain_http() && grant.level == SiteLevel::Operate {
            return Err(InvalidRights::PlainSite(site.to_string()));
        }
    }
    Ok(())
}

/// Which data scopes the rows of an agent in `agent_file_permissions` open (research R3, FR-020):
/// a scope's tools appear once any row covers its kind and action; the service checks the reach of
/// each call as before and asks for a storage without a row. An external agent has no row until
/// the user grants one, not even the device.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DataRights {
    pub files_read: bool,
    pub files_write: bool,
    pub file_shares: bool,
    pub sync_rules: bool,
    pub contacts_read: bool,
    pub contacts_write: bool,
}

impl DataRights {
    pub fn of(files: &AgentGrants, contacts: &[(String, AgentFileStatus)]) -> Self {
        let device = files.device == Some(DeviceGrant::Granted);
        let stored = files
            .storages
            .values()
            .chain(files.folders.values().map(|folder| &folder.grant));
        let (mut read, mut write) = (device, device);
        for grant in stored {
            read |= *grant != StorageGrant::Denied;
            write |= *grant == StorageGrant::ReadWrite;
        }
        let contact_grants = grants_from(contacts);
        Self {
            files_read: read,
            files_write: write,
            file_shares: files.file_shares,
            sync_rules: files.sync_rules,
            contacts_read: !contact_grants.is_empty(),
            contacts_write: contact_grants
                .iter()
                .any(|grant| grant.action == GrantAction::ReadWrite),
        }
    }

    /// Whether the data scope `scope` is open; `None` for a scope that is no data scope.
    fn covers(self, scope: &str) -> Option<bool> {
        match scope {
            "files.read" => Some(self.files_read),
            "files.write" => Some(self.files_write),
            "files.shares" => Some(self.file_shares),
            "files.syncRules" => Some(self.sync_rules),
            "contacts.read" => Some(self.contacts_read),
            "contacts.write" => Some(self.contacts_write),
            _ => None,
        }
    }
}
