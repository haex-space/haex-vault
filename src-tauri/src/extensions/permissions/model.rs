//! Kinds, actions, states and scopes of extension permissions (contracts/permissions.md).

use uuid::Uuid;

use super::target::{RequestTarget, Target};
use crate::identity::VAULT_SCOPE_UUID;
use crate::model_jobs::effort::Level;
use crate::net_class::AddressClass;

/// The `vault_device_uuid` of a permission that holds on every own device (ADR-0001 sentinel).
pub const VAULT_WIDE: Uuid = VAULT_SCOPE_UUID;

/// What a permission is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermissionKind {
    Database,
    Filesystem,
    Web,
    Notifications,
    Passwords,
    RemoteStorage,
    Mail,
    Shell,
    /// One encrypted folder of a storage (spec 048 FR-036): granted only by the user when asked,
    /// never from a manifest (FR-037).
    EncryptedFolder,
    /// The address book (spec 051 FR-029): only `read`, of every contact (`*`) or of the members
    /// of a group, by its name.
    Contacts,
    /// A tool the extension offers to the agent (spec 018): declared in the manifest's `tools`,
    /// the action is its effect and the target its name; `*` stands for every tool.
    AgentTool,
    /// Use of one model of haex-vault, or of every model (`*`), with an effort (spec 055 R3): the
    /// action is the effort the user chose for it. Granted only by the user, when
    /// asked, never from a manifest.
    Model,
    /// Sending the data of a model job to one provider outside this device (spec 055 R3): the
    /// action is `send`, the target the provider's id. Never a wildcard.
    ModelDestination,
    /// Channels to the same extension on devices of other vaults (spec 057): only `connect` on
    /// `*`, vault-wide.
    Peers,
}

impl PermissionKind {
    pub const ALL: [PermissionKind; 14] = [
        Self::Database,
        Self::Filesystem,
        Self::Web,
        Self::Notifications,
        Self::Passwords,
        Self::RemoteStorage,
        Self::Mail,
        Self::Shell,
        Self::EncryptedFolder,
        Self::Contacts,
        Self::AgentTool,
        Self::Model,
        Self::ModelDestination,
        Self::Peers,
    ];

    /// The stored name; anything else is not a kind haex-vault knows (FR-022).
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    /// The stored spelling of this permission kind, also used in install previews.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Database => "database",
            Self::Filesystem => "filesystem",
            Self::Web => "web",
            Self::Notifications => "notifications",
            Self::Passwords => "passwords",
            Self::RemoteStorage => "remoteStorage",
            Self::Mail => "mail",
            Self::Shell => "shell",
            Self::EncryptedFolder => "encryptedFolder",
            Self::Contacts => "contacts",
            Self::AgentTool => "agentTool",
            Self::Model => "model",
            Self::ModelDestination => "modelDestination",
            Self::Peers => "peers",
        }
    }

    /// Whether a remembered permission of this kind with `target` holds only on the device that
    /// granted it: programs (`shell`) differ per device (Clarifications 2026-10-06), and so does
    /// what a name or address of this computer or of the own network stands for (spec 123 R5).
    /// Every other permission, the file system included, holds on every own device; nobody chooses.
    pub fn device_scoped_for(self, target: &str) -> bool {
        match self {
            Self::Shell => true,
            Self::Web => matches!(
                Target::parse(self, target),
                Some(Target::Url(pattern)) if pattern.class != AddressClass::Public
            ),
            _ => false,
        }
    }

    /// The `vault_device_uuid` a remembered permission of this kind with `target` is written with
    /// on `device`.
    pub fn scope_for(self, target: &str, device: Uuid) -> Uuid {
        if self.device_scoped_for(target) {
            device
        } else {
            VAULT_WIDE
        }
    }

    /// Whether a remembered permission of this kind with `target` may have the scope
    /// `vault_device_uuid`: a device for a device-scoped one, vault-wide for every other.
    pub fn fits_target(self, target: &str, vault_device_uuid: Uuid) -> bool {
        self.device_scoped_for(target) == (vault_device_uuid != VAULT_WIDE)
    }
}

/// What the extension wants to do.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Action {
    Read,
    ReadWrite,
    /// One HTTP method (upper case, a token such as `GET` or `PROPFIND`).
    Method(String),
    /// Every HTTP method.
    AnyMethod,
    Show,
    Fetch,
    Send,
    Poll,
    Execute,
    /// Propose a new storage endpoint on a host (spec 038 FR-009b); `readWrite` does not cover it.
    Add,
    /// The effects of an agent tool besides `read` (spec 018).
    Change,
    Destructive,
    /// Every effect: the `*` row of an extension's agent tools.
    AnyEffect,
    /// The effort the user chose for a model (spec 055 FR-036): `none` < `low` < `medium` < `high` <
    /// `xhigh` < `max`, a higher one covers a lower one, so that the grant also answers the question
    /// whether the model may be used at all.
    Effort(Level),
    /// Open channels to other vaults (spec 057, `peers`), or a WebSocket through the host (spec 123,
    /// `web`); covers only itself, so the `*` of `web` (every HTTP method) never includes it.
    Connect,
}

impl Action {
    /// Parses the stored action of `kind`; an action the kind does not have is absent (FR-022).
    pub fn parse(kind: PermissionKind, value: &str) -> Option<Self> {
        use PermissionKind as K;
        match (kind, value) {
            (
                K::Database | K::Filesystem | K::Passwords | K::RemoteStorage | K::EncryptedFolder,
                "read",
            ) => Some(Self::Read),
            (
                K::Database | K::Filesystem | K::Passwords | K::RemoteStorage | K::EncryptedFolder,
                "readWrite",
            ) => Some(Self::ReadWrite),
            (K::Contacts, "read") => Some(Self::Read),
            (K::Web, "*") => Some(Self::AnyMethod),
            (K::Web, "connect") => Some(Self::Connect),
            (K::Web, method) if is_http_method(method) => Some(Self::Method(method.to_owned())),
            (K::Notifications, "show") => Some(Self::Show),
            (K::Mail, "fetch") => Some(Self::Fetch),
            (K::Mail, "send") => Some(Self::Send),
            (K::Mail, "poll") => Some(Self::Poll),
            (K::Shell, "execute") => Some(Self::Execute),
            (K::RemoteStorage, "add") => Some(Self::Add),
            (K::AgentTool, "read") => Some(Self::Read),
            (K::AgentTool, "change") => Some(Self::Change),
            (K::AgentTool, "destructive") => Some(Self::Destructive),
            (K::AgentTool, "*") => Some(Self::AnyEffect),
            (K::Model, effort) => Level::parse(effort).map(Self::Effort),
            (K::ModelDestination, "send") => Some(Self::Send),
            (K::Peers, "connect") => Some(Self::Connect),
            _ => None,
        }
    }

    /// The stored form, the inverse of [`Action::parse`].
    pub fn as_string(&self) -> String {
        match self {
            Self::Read => "read".to_owned(),
            Self::ReadWrite => "readWrite".to_owned(),
            Self::Method(method) => method.clone(),
            Self::AnyMethod | Self::AnyEffect => "*".to_owned(),
            Self::Show => "show".to_owned(),
            Self::Fetch => "fetch".to_owned(),
            Self::Send => "send".to_owned(),
            Self::Poll => "poll".to_owned(),
            Self::Execute => "execute".to_owned(),
            Self::Add => "add".to_owned(),
            Self::Change => "change".to_owned(),
            Self::Destructive => "destructive".to_owned(),
            Self::Effort(level) => level.as_str().to_owned(),
            Self::Connect => "connect".to_owned(),
        }
    }

    /// Whether a permission for `self` covers a request for `requested`: `readWrite` covers
    /// `read`, `*` covers every method or every effect, a higher effort covers a lower one,
    /// everything else only itself.
    pub fn covers(&self, requested: &Action) -> bool {
        match (self, requested) {
            (Self::ReadWrite, Self::Read) => true,
            (Self::AnyMethod, Self::Method(_)) => true,
            (Self::AnyEffect, Self::Read | Self::Change | Self::Destructive) => true,
            (Self::Effort(granted), Self::Effort(asked)) => granted >= asked,
            _ => self == requested,
        }
    }
}

/// An HTTP method token: 1 to 20 upper-case ASCII letters.
fn is_http_method(value: &str) -> bool {
    (1..=20).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_uppercase())
}

/// The state of a permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionStatus {
    Granted,
    Denied,
    Ask,
}

impl PermissionStatus {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "granted" => Some(Self::Granted),
            "denied" => Some(Self::Denied),
            "ask" => Some(Self::Ask),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Denied => "denied",
            Self::Ask => "ask",
        }
    }
}

/// Where a remembered permission holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantScope {
    /// On every own device.
    Vault,
    /// Only on this device (`vault_device_uuid`).
    Device(Uuid),
}

impl GrantScope {
    pub fn from_device_column(vault_device_uuid: Uuid) -> Self {
        if vault_device_uuid == VAULT_WIDE {
            Self::Vault
        } else {
            Self::Device(vault_device_uuid)
        }
    }

    pub fn device_column(self) -> Uuid {
        match self {
            Self::Vault => VAULT_WIDE,
            Self::Device(uuid) => uuid,
        }
    }

    /// Whether the permission holds on `device`.
    pub fn holds_on(self, device: Uuid) -> bool {
        match self {
            Self::Vault => true,
            Self::Device(uuid) => uuid == device,
        }
    }
}

/// One permission as stored or held for the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    pub kind: PermissionKind,
    pub action: Action,
    pub target: Target,
    pub status: PermissionStatus,
    pub scope: GrantScope,
}

impl Permission {
    /// Parses a stored row. A row with an unknown kind, action, target or status is **absent**,
    /// never read as another permission (FR-022).
    pub fn from_row(
        kind: &str,
        action: &str,
        target: &str,
        status: &str,
        vault_device_uuid: Uuid,
    ) -> Option<Self> {
        let kind = PermissionKind::parse(kind)?;
        Some(Self {
            kind,
            action: Action::parse(kind, action)?,
            target: Target::parse(kind, target)?,
            status: PermissionStatus::parse(status)?,
            scope: GrantScope::from_device_column(vault_device_uuid),
        })
    }

    /// Whether this permission is about `request`: same kind, an action that covers it and a
    /// target that matches it. The state is not looked at here.
    pub fn applies_to(&self, request: &PermissionRequest) -> bool {
        self.kind == request.kind
            && self.action.covers(&request.action)
            && self.target.matches(&request.target)
    }
}

/// What an extension asks for at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionRequest {
    pub kind: PermissionKind,
    pub action: Action,
    pub target: RequestTarget,
}
