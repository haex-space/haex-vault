//! The types of the message history that cross to the interface (spec 117 `contracts/commands.md`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The kind of an entry. Only toasts are `success` (research R6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum MessageHistoryKind {
    Error,
    Warning,
    Success,
    Info,
}

impl MessageHistoryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Success => "success",
            Self::Info => "info",
        }
    }

    /// The kind stored in a row; `None` for a text no kind has (a row written by hand).
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Error, Self::Warning, Self::Success, Self::Info]
            .into_iter()
            .find(|kind| kind.as_str() == text)
    }
}

/// Where an entry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum MessageHistorySource {
    Toast,
    Log,
    Extension,
}

impl MessageHistorySource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Toast => "toast",
            Self::Log => "log",
            Self::Extension => "extension",
        }
    }
}

/// A toast as the recorder sends it (research R2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct MessageHistoryToast {
    /// Random, from the recorder; the same toast sends the same id again (an upsert).
    pub id: String,
    pub kind: MessageHistoryKind,
    pub title: String,
    pub description: Option<String>,
    /// The app or extension of the focused tab, or the extension that raised it (research R4).
    pub origin: String,
    /// Unix milliseconds of the first showing.
    #[ts(type = "number")]
    pub first_at: i64,
    /// Unix milliseconds of the last update or repeat.
    #[ts(type = "number")]
    pub last_at: i64,
    /// How often the same toast came within 10 seconds; at least 1.
    #[ts(type = "number")]
    pub repeats: i64,
}

/// A position in the order of the list: `(at, source, key)`. An empty `source` and `key` sort
/// before every entry of that time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct MessageHistoryCursor {
    #[ts(type = "number")]
    pub at: i64,
    pub source: String,
    pub key: String,
}

/// What a page asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct MessageHistoryQuery {
    /// Empty: all.
    pub kinds: Vec<MessageHistoryKind>,
    /// Empty: all.
    pub sources: Vec<MessageHistorySource>,
    /// Contains, case ignored, over title, text and origin.
    pub text: Option<String>,
    /// The entries after this cursor, nearest first (new entries while the page is open).
    pub newer_than: Option<MessageHistoryCursor>,
    /// The entries before this cursor, newest first ("Ältere laden").
    pub older_than: Option<MessageHistoryCursor>,
    /// Clamped to 1…200.
    pub limit: u32,
}

/// One entry of the list, from any source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct MessageHistoryEntry {
    pub source: MessageHistorySource,
    /// Stable across reads: the toast id, the log record's key, the extension entry's id.
    pub key: String,
    /// Unix milliseconds; for a toast its last showing.
    #[ts(type = "number")]
    pub at: i64,
    /// Toasts only.
    #[ts(type = "number | null")]
    pub first_at: Option<i64>,
    pub kind: MessageHistoryKind,
    /// The level as the log or the extension wrote it; none for a toast.
    pub level: Option<String>,
    pub origin: String,
    pub title: String,
    pub text: Option<String>,
    /// Toasts only.
    #[ts(type = "number | null")]
    pub repeats: Option<i64>,
}

impl MessageHistoryEntry {
    /// The cursor that points at this entry.
    pub fn cursor(&self) -> MessageHistoryCursor {
        MessageHistoryCursor {
            at: self.at,
            source: self.source.as_str().to_owned(),
            key: self.key.clone(),
        }
    }
}

/// One page of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct MessageHistoryPage {
    pub entries: Vec<MessageHistoryEntry>,
    /// Entries remain beyond the page: older ones, or newer ones for a `newerThan` read.
    pub more: bool,
    /// False when the diagnostic log could not be read (FR-014); the toasts are still listed.
    pub log_readable: bool,
}

/// How far back each source reaches: the Unix milliseconds of its oldest entry, `null` when it holds
/// none (FR-008).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct MessageHistoryReach {
    #[ts(type = "number | null")]
    pub toasts: Option<i64>,
    #[ts(type = "number | null")]
    pub log: Option<i64>,
    #[ts(type = "number | null")]
    pub extensions: Option<i64>,
}

/// The entry a ticket is drafted from (`contracts/commands.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct MessageHistoryEntryRef {
    pub source: MessageHistorySource,
    pub key: String,
    /// Unix milliseconds.
    #[ts(type = "number")]
    pub at: i64,
}

/// The draft of a bug ticket (research R10, R11); every text has passed `report::scrub`. Nothing is
/// opened or sent by building it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct MessageHistoryTicket {
    pub title: String,
    pub environment: String,
    /// The full draft: for "Kopieren" and the preview.
    pub body: String,
    /// The body the link carries: `body`, or its short form when `shortened`.
    pub link_body: String,
    /// The new-issue form with `title` and `linkBody`, at most 7 000 characters.
    pub link: String,
    /// The link holds the short body; the full one is to be pasted.
    pub shortened: bool,
    /// The repository's private vulnerability report, for a security finding.
    pub security_link: String,
}
