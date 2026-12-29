//! The browser rights group: the scope, how far an agent may act on one website, the rule for page requests, and the sites the user listed.

use crate::agent_browser::sites::Site;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// The scope of the browser tools (spec 065); it belongs to the group `browser`, not to
/// "haex-vault bedienen".
pub const BROWSER_SCOPE: &str = "browser";

/// How far an agent may act on one website (spec 065 FR-005, FR-008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum SiteLevel {
    /// Open, read, follow links, scroll, screenshots.
    Read,
    /// Also type, choose, click; submitting still asks.
    Operate,
    /// Never open: the user's blocklist (FR-047). Only a listed website can be blocked, never
    /// "all other websites" (`BrowserRights::all` is `None` for nothing).
    Blocked,
}

impl SiteLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Operate => "operate",
            Self::Blocked => "blocked",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "operate" => Some(Self::Operate),
            "blocked" => Some(Self::Blocked),
            _ => None,
        }
    }

    /// Whether a website at this level may be opened at all.
    pub fn opens(self) -> bool {
        !matches!(self, Self::Blocked)
    }
}

/// What an agent's browser does with a request a page sends to a website, without asking
/// (spec 065 FR-044): the user's "Für diese Website merken".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum RequestRule {
    /// Send it.
    Allow,
    /// Refuse it.
    Deny,
}

impl RequestRule {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "allow" => Some(Self::Allow),
            "deny" => Some(Self::Deny),
            _ => None,
        }
    }
}

/// One website the user listed: allowed for reading or operating, or blocked (FR-047).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct SiteGrant {
    pub level: SiteLevel,
    /// "Für diese Website merken": filling credentials asks no more (spec 065 FR-021).
    #[serde(default)]
    pub fill_remembered: bool,
}

/// The rights group `browser` (spec 065 data-model.md). Present means on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct BrowserRights {
    /// Handed-over tabs in the user's own browser (US6).
    #[serde(default)]
    pub user_browser: bool,
    #[serde(default)]
    #[ts(as = "BTreeMap<String, SiteGrant>")]
    pub sites: BTreeMap<Site, SiteGrant>,
    /// Rules for the requests a page sends to a website (FR-044), by the website they go to.
    #[serde(default)]
    #[ts(as = "BTreeMap<String, RequestRule>")]
    pub requests: BTreeMap<Site, RequestRule>,
    /// The password entry a remembered fill used, by website (FR-021): another entry asks again.
    /// A remembered fill without one (stored before this) asks once.
    #[serde(default)]
    #[ts(as = "Option<BTreeMap<String, String>>", optional)]
    pub fill_entries: BTreeMap<Site, String>,
    /// What the agent may do on every website not listed in `sites` (FR-043); `None` is nothing,
    /// and `Blocked` is no valid level here (`validate`, FR-047). A website of `sites` is an
    /// exception and wins, also as a blocked one; `http` never gets more than reading (R9).
    #[serde(default)]
    #[ts(optional = nullable)]
    pub all: Option<SiteLevel>,
}

impl BrowserRights {
    /// A group switched on from now on: every website may be operated (FR-043). A group stored
    /// before has no level for all websites and keeps `None`.
    pub fn switched_on() -> Self {
        Self {
            all: Some(SiteLevel::Operate),
            ..Self::default()
        }
    }
}
