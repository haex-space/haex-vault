//! The kind, transport, status and approval mode of a registered agent, with their text forms.

use crate::chat::tools::permission::PermissionMode;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What kind of agent a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum AgentKind {
    /// Any MCP client that started the helper or connected over HTTP.
    External,
    ClaudeCodeDelegate,
    CodexDelegate,
    AbacusDelegate,
}

impl AgentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::External => "external",
            Self::ClaudeCodeDelegate => "claude_code_delegate",
            Self::CodexDelegate => "codex_delegate",
            Self::AbacusDelegate => "abacus_delegate",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "external" => Some(Self::External),
            "claude_code_delegate" => Some(Self::ClaudeCodeDelegate),
            "codex_delegate" => Some(Self::CodexDelegate),
            "abacus_delegate" => Some(Self::AbacusDelegate),
            _ => None,
        }
    }
}

/// How the agent reaches haex-vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum Transport {
    /// The `--mcp-agent` helper over a Unix socket or a named pipe.
    Ipc,
    Http,
    /// A blocked row saved by a newer build with a transport this one cannot use. Kept visible so
    /// the user can remove the block; `parse` intentionally still refuses it for active rows.
    Unknown,
}

impl Transport {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Ipc => "ipc",
            Self::Http => "http",
            Self::Unknown => "unknown",
        }
    }

    pub(in super::super) fn parse(value: &str) -> Option<Self> {
        match value {
            "ipc" => Some(Self::Ipc),
            "http" => Some(Self::Http),
            _ => None,
        }
    }
}

/// The state of a row (data-model.md, "Zustände").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum AgentStatus {
    Registered,
    Expired,
    Blocked,
}

impl AgentStatus {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Registered => "registered",
            Self::Expired => "expired",
            Self::Blocked => "blocked",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "registered" => Some(Self::Registered),
            "expired" => Some(Self::Expired),
            "blocked" => Some(Self::Blocked),
            _ => None,
        }
    }
}

/// The approval mode of one agent (FR-021, ADR-0006). An external agent always runs in `Auto`: haex-vault
/// is an MCP server like any other, the agent profile decides what it may do, and haex-vault asks only
/// before a destructive call or one that hands out a secret. A model of an Abo-Agent follows the
/// mode of the chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum AgentMode {
    #[default]
    Manual,
    Auto,
    Plan,
}

impl AgentMode {
    pub(in super::super) fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Auto => "auto",
            Self::Plan => "plan",
        }
    }

    /// The gate's mode (`chat::tools::permission`).
    pub fn permission_mode(self) -> PermissionMode {
        match self {
            Self::Manual => PermissionMode::Manual,
            Self::Auto => PermissionMode::Auto,
            Self::Plan => PermissionMode::Plan,
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match PermissionMode::parse(value)? {
            PermissionMode::Manual => Some(Self::Manual),
            PermissionMode::Auto => Some(Self::Auto),
            PermissionMode::Plan => Some(Self::Plan),
        }
    }
}
