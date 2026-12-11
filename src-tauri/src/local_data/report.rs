//! What a deletion reports (spec 112, contract `LocalDataReport`).

use serde::Serialize;
use ts_rs::TS;

use super::Scope;

/// Something a deletion could not remove, and why. `what` is a file name or a table, `why` the text
/// of the system's error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct LocalDataLeft {
    pub what: String,
    pub why: String,
}

/// The result of deleting one kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct LocalDataReport {
    pub kind_id: String,
    #[ts(type = "import(\"./LocalDataScope.js\").LocalDataScope")]
    pub scope: Scope,
    /// What the kind took before minus what it takes now; 0 when nothing shrank.
    #[ts(type = "number")]
    pub freed_bytes: u64,
    /// Why the reported byte count is partial or unavailable. The deletion still completed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(type = "string", optional)]
    pub measurement_error: Option<String>,
    /// `true` when the vault file was compacted and its write-ahead log folded in, or when nothing in the
    /// vault file changed. `false`: old pages may remain in the file or the `-wal`.
    pub compacted: bool,
    /// Only when the compaction was skipped for want of room: the free space it needs.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(type = "number", optional)]
    pub needs_bytes: Option<u64>,
    /// What stayed; empty on success.
    #[ts(type = "Array<import(\"./LocalDataLeft.js\").LocalDataLeft>")]
    pub left: Vec<LocalDataLeft>,
}
