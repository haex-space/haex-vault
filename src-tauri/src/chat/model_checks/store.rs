//! Rows of the model checks (spec 113, data-model.md): what the checks of a local model's output
//! format found on a device, one row per device, model and check in `model_checks`.
//!
//! A row **holds** for the hash of the file that was loaded and the two versions it carries; a
//! replaced file or a new version makes it stale, and its check runs again. A check that did not
//! finish has no row. Every read and write names the device: a row of another device, synced or
//! carried by a copied vault file, is no result of this one.

use haex_crdt::rusqlite::{params, Row};
use haex_crdt::CrdtTransaction;
use serde::Serialize;
use uuid::Uuid;

use crate::storage::query::Query;

/// One fixed request against a loaded model (data-model.md, "Check").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    ToolCall,
    ToolRoundTrip,
    ThinkingOff,
    ThinkingOn,
}

impl Check {
    /// Every check this store has a name for, in the order a run asks them. Which of them a build runs is
    /// [`super::SUITE`].
    pub const ALL: [Check; 4] = [
        Check::ToolCall,
        Check::ToolRoundTrip,
        Check::ThinkingOff,
        Check::ThinkingOn,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Check::ToolCall => "tool_call",
            Check::ToolRoundTrip => "tool_round_trip",
            Check::ThinkingOff => "thinking_off",
            Check::ThinkingOn => "thinking_on",
        }
    }

    pub fn from_name(name: &str) -> Option<Check> {
        Check::ALL.into_iter().find(|check| check.as_str() == name)
    }
}

/// How a finished check ended. A check that did not finish is no status: it has no row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Passed,
    Failed,
    Skipped,
    Error,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Passed => "passed",
            Status::Failed => "failed",
            Status::Skipped => "skipped",
            Status::Error => "error",
        }
    }

    fn from_name(name: &str) -> Option<Status> {
        [
            Status::Passed,
            Status::Failed,
            Status::Skipped,
            Status::Error,
        ]
        .into_iter()
        .find(|status| status.as_str() == name)
    }
}

/// Why a check failed: a named reason a maintainer reads to know where to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    LeakedToolCall,
    LeakedThinking,
    NoCall,
    CallNotValid,
    NoAnswerAfterResult,
}

impl FailureKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FailureKind::LeakedToolCall => "leaked_tool_call",
            FailureKind::LeakedThinking => "leaked_thinking",
            FailureKind::NoCall => "no_call",
            FailureKind::CallNotValid => "call_not_valid",
            FailureKind::NoAnswerAfterResult => "no_answer_after_result",
        }
    }

    fn from_name(name: &str) -> Option<FailureKind> {
        [
            FailureKind::LeakedToolCall,
            FailureKind::LeakedThinking,
            FailureKind::NoCall,
            FailureKind::CallNotValid,
            FailureKind::NoAnswerAfterResult,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == name)
    }
}

/// The two versions a result holds under: the checks themselves and the engine's output support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Versions {
    pub suite: u32,
    pub support: u32,
}

/// One stored result. Holds no conversation text and no answer of a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckRow {
    pub model_id: String,
    pub check: Check,
    pub status: Status,
    pub failure_kind: Option<FailureKind>,
    /// The fixed marker string a leak matched, never the answer text.
    pub matched_marker: Option<String>,
    pub duration_ms: u64,
    pub completion_tokens: Option<u32>,
    pub file_sha256: String,
    pub versions: Versions,
    /// Epoch milliseconds.
    pub finished_at: i64,
}

impl CheckRow {
    /// Whether this result still applies to the file with `file_sha256` under `versions`.
    pub fn holds(&self, file_sha256: &str, versions: Versions) -> bool {
        self.file_sha256 == file_sha256 && self.versions == versions
    }
}

fn read_row(row: &Row<'_>) -> haex_crdt::rusqlite::Result<Option<CheckRow>> {
    let check: String = row.get(1)?;
    let status: String = row.get(2)?;
    let kind: Option<String> = row.get(3)?;
    let duration: i64 = row.get(5)?;
    let tokens: Option<i64> = row.get(6)?;
    let suite: i64 = row.get(8)?;
    let support: i64 = row.get(9)?;
    // A row of a check or status this build does not know (a newer build wrote it) reads as absent.
    let (Some(check), Some(status)) = (Check::from_name(&check), Status::from_name(&status)) else {
        return Ok(None);
    };
    Ok(Some(CheckRow {
        model_id: row.get(0)?,
        check,
        status,
        failure_kind: kind.as_deref().and_then(FailureKind::from_name),
        matched_marker: row.get(4)?,
        duration_ms: u64::try_from(duration).unwrap_or(0),
        completion_tokens: tokens.and_then(|t| u32::try_from(t).ok()),
        file_sha256: row.get(7)?,
        versions: Versions {
            suite: u32::try_from(suite).unwrap_or(0),
            support: u32::try_from(support).unwrap_or(0),
        },
        finished_at: row.get(10)?,
    }))
}

/// Every stored row of `model_id` for `device`, holding or stale.
pub fn rows(q: &mut impl Query, device: Uuid, model_id: &str) -> haex_crdt::Result<Vec<CheckRow>> {
    let read = q.query_map(
        "SELECT model_id, check_name, status, failure_kind, matched_marker, duration_ms, \
                completion_tokens, file_sha256, suite_version, support_version, finished_at \
         FROM model_checks WHERE vault_device_uuid = ?1 AND model_id = ?2",
        params![device.to_string(), model_id],
        read_row,
    )?;
    Ok(read.into_iter().flatten().collect())
}

/// The `expected` checks without a row that holds: what a run has to ask. Empty means the model is
/// offered without a wait.
pub fn missing(
    rows: &[CheckRow],
    expected: &[Check],
    file_sha256: &str,
    versions: Versions,
) -> Vec<Check> {
    expected
        .iter()
        .copied()
        .filter(|check| {
            !rows
                .iter()
                .any(|row| row.check == *check && row.holds(file_sha256, versions))
        })
        .collect()
}

/// Writes one finished check of `device`, replacing the row of the same model and check. Each check is
/// written the moment it finishes, so a run that is cut off keeps what it had.
///
/// Check-then-write, not `INSERT ... ON CONFLICT DO UPDATE`: on a tracked table the conflict form fires
/// both row triggers in one statement and their dirty-table writes collide (see
/// `storage::preferences::insert_or_update`).
pub fn write_row(
    tx: &mut CrdtTransaction<'_>,
    device: Uuid,
    row: &CheckRow,
) -> haex_crdt::Result<()> {
    let device = device.to_string();
    let exists = tx
        .query_row(
            "SELECT COUNT(*) FROM model_checks \
             WHERE vault_device_uuid = ?1 AND model_id = ?2 AND check_name = ?3",
            params![device, row.model_id, row.check.as_str()],
            |r| r.get::<_, i64>(0),
        )?
        .unwrap_or(0);
    let failure_kind = row.failure_kind.map(FailureKind::as_str);
    let duration = i64::try_from(row.duration_ms).unwrap_or(i64::MAX);
    let tokens = row.completion_tokens.map(i64::from);
    let (suite, support) = (
        i64::from(row.versions.suite),
        i64::from(row.versions.support),
    );
    if exists > 0 {
        tx.execute(
            "UPDATE model_checks SET status = ?1, failure_kind = ?2, matched_marker = ?3, \
               duration_ms = ?4, completion_tokens = ?5, file_sha256 = ?6, suite_version = ?7, \
               support_version = ?8, finished_at = ?9 \
             WHERE vault_device_uuid = ?10 AND model_id = ?11 AND check_name = ?12",
            params![
                row.status.as_str(),
                failure_kind,
                row.matched_marker,
                duration,
                tokens,
                row.file_sha256,
                suite,
                support,
                row.finished_at,
                device,
                row.model_id,
                row.check.as_str(),
            ],
        )?;
    } else {
        tx.execute(
            "INSERT INTO model_checks \
               (vault_device_uuid, model_id, check_name, status, failure_kind, matched_marker, \
                duration_ms, completion_tokens, file_sha256, suite_version, support_version, \
                finished_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                device,
                row.model_id,
                row.check.as_str(),
                row.status.as_str(),
                failure_kind,
                row.matched_marker,
                duration,
                tokens,
                row.file_sha256,
                suite,
                support,
                row.finished_at,
            ],
        )?;
    }
    Ok(())
}

/// One check as the settings page shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportCheck {
    pub name: Check,
    pub status: Status,
    pub failure_kind: Option<FailureKind>,
    pub matched_marker: Option<String>,
    pub duration_ms: u64,
    /// The row no longer holds: the file or a version changed since it ran.
    pub stale: bool,
}

/// What the settings page and the picker read for one model.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub model_id: String,
    pub checks: Vec<ReportCheck>,
    /// Checks without a row that holds.
    pub missing: Vec<Check>,
    /// Tokens per second over the holding rows that carry a token count; one rough measurement.
    pub tokens_per_second: Option<f64>,
    /// At least one holding row failed (the hint of the model picker).
    pub has_finding: bool,
}

/// Builds the report of `model_id` from its rows for the current file and versions; `expected` are the
/// checks the running build asks.
pub fn report(
    model_id: &str,
    rows: &[CheckRow],
    expected: &[Check],
    file_sha256: &str,
    versions: Versions,
) -> Report {
    let checks = rows
        .iter()
        .map(|row| ReportCheck {
            name: row.check,
            status: row.status,
            failure_kind: row.failure_kind,
            matched_marker: row.matched_marker.clone(),
            duration_ms: row.duration_ms,
            stale: !row.holds(file_sha256, versions),
        })
        .collect();
    let holding = || rows.iter().filter(|row| row.holds(file_sha256, versions));
    // ponytail: the figure includes prompt processing and the first cold run, so it undershoots the
    // steady rate. Upgrade path: take the rate of the last check only.
    let (tokens, millis) = holding()
        .filter_map(|row| {
            row.completion_tokens
                .map(|t| (u64::from(t), row.duration_ms))
        })
        .fold((0u64, 0u64), |(t, m), (dt, dm)| (t + dt, m + dm));
    Report {
        model_id: model_id.to_owned(),
        checks,
        missing: missing(rows, expected, file_sha256, versions),
        tokens_per_second: (millis > 0).then(|| tokens as f64 * 1000.0 / millis as f64),
        has_finding: holding().any(|row| row.status == Status::Failed),
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod store_tests;
