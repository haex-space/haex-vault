//! Suites delivered by an extension (spec 111 R7, R8, contracts/test-extension.md).
//!
//! An extension that follows the contract writes its results into its own table
//! `selftest_results_no_sync`; the app calls its tool `selftest_run`, reads the rows of the run,
//! validates every one, keeps the valid ones labelled with the extension, counts the rest with the
//! reason, and empties the buffer. The extension is not trusted: its rows are a claim, bounded in
//! number, size and form, and shown as text only (FR-011).
//!
//! The call and the two accesses to the table sit behind [`ExtensionBackend`], so everything here
//! is tested without a frame or a vault.

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use async_trait::async_trait;

use super::report::DroppedRows;
use super::store::ResultRow;

/// The most rows kept per run and extension.
pub const MAX_ROWS: usize = 500;
/// The most text kept per run and extension, summed over the kept rows.
pub const MAX_BYTES: usize = 256 * 1024;
/// How many rows one read asks for: twice the limit, so what the limit drops is still counted
/// without reading a table a hostile extension filled.
pub const READ_LIMIT: usize = 2 * MAX_ROWS;

pub(super) const MAX_CHECK_ID: usize = 128;
pub(super) const MAX_NAME: usize = 256;
pub(super) const MAX_DETAIL: usize = 8 * 1024;
const MAX_DURATION_MS: i64 = 3_600_000;
const OUTCOMES: [&str; 5] = [
    "passed",
    "failed",
    "skipped",
    "not_applicable",
    "measurement",
];

/// The extension whose results these are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionRef {
    pub id: String,
    pub name: String,
}

/// One row as the extension wrote it. The extension owns the table, so any column can be empty
/// or hold the wrong kind of value; the read turns what it cannot use into `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawRow {
    pub seq: Option<i64>,
    pub suite: Option<String>,
    pub check_id: Option<String>,
    pub name: Option<String>,
    pub outcome: Option<String>,
    pub duration_ms: Option<i64>,
    pub detail: Option<String>,
    pub value: Option<f64>,
    pub unit: Option<String>,
    pub target: Option<f64>,
}

/// The rows of one read, and how many more the table held than it returned.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawRows {
    pub rows: Vec<RawRow>,
    pub omitted: u64,
}

/// What a harvest produced: the results to store, and what was dropped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Harvest {
    pub rows: Vec<ResultRow>,
    pub dropped: Vec<DroppedRows>,
    /// The buffer could not be read, so nothing was taken over from it.
    pub unread: bool,
}

/// What a suite of an extension delivers: the same as a harvest, including the failed checks the
/// app adds when the call or the buffer went wrong.
pub type Delivered = Harvest;

/// Row and text allowance shared by every suite call of one extension in a run.
///
/// The run coordinator creates one budget per extension and passes it to each `harvest` and
/// `run_suite` call. Read-window limits remain per call.
#[derive(Debug, Default)]
pub struct HarvestBudget {
    kept_rows: usize,
    kept_bytes: usize,
    seen_seq: HashSet<i64>,
    /// Rows already harvested that may still be in the buffer.
    buffered: Vec<RawRow>,
}

impl HarvestBudget {
    /// The caller emptied the buffer: what it holds from now on is new.
    pub fn buffer_emptied(&mut self) {
        self.buffered.clear();
    }
}

/// Why a call of `selftest_run` did not end well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FailureKind {
    /// The frame did not start (a policy, the web view): nothing ran.
    NotStarted,
    /// The deadline passed.
    TimedOut,
    /// The call ended with an error or the connection broke.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallFailure {
    pub kind: FailureKind,
    /// The reason the host saw.
    pub message: String,
}

/// What the app needs from the extension and its table.
#[async_trait]
pub trait ExtensionBackend: Send + Sync {
    /// Calls `selftest_run` for `suite` and waits for its end or `deadline`.
    async fn call(&self, run_id: &str, suite: &str, deadline: Duration) -> Result<(), CallFailure>;
    /// Reads at most `limit` rows of `run_id`, in `seq` order.
    async fn read_rows(&self, run_id: &str, limit: usize) -> Result<RawRows, String>;
    /// Deletes every row of `run_id`, valid or not.
    async fn delete_rows(&self, run_id: &str) -> Result<(), String>;
}

/// Why a row is dropped. The text is what the report shows.
#[derive(Clone, Copy)]
enum Why {
    UnknownOutcome,
    UnknownSuite,
    TextTooLong,
    MissingField,
    DurationOutOfRange,
    NotFinite,
    DuplicateSeq,
    TooManyRows,
    NotRead,
    TooMuchText,
}

impl Why {
    fn reason(self) -> &'static str {
        match self {
            Self::UnknownOutcome => "unknown outcome",
            Self::UnknownSuite => "unknown suite",
            Self::TextTooLong => "text too long",
            Self::MissingField => "missing field",
            Self::DurationOutOfRange => "duration out of range",
            Self::NotFinite => "number not finite",
            Self::DuplicateSeq => "duplicate seq",
            Self::TooManyRows => "more than 500 rows",
            Self::NotRead => "not read: past the read window",
            Self::TooMuchText => "more than 256 KiB",
        }
    }
}

/// A row that passed every rule.
struct Valid {
    seq: i64,
    row: ResultRow,
    bytes: usize,
}

fn valid(extension: &ExtensionRef, suites: &[String], raw: RawRow) -> Result<Valid, Why> {
    let (Some(seq), Some(suite), Some(check_id), Some(name), Some(outcome), Some(duration_ms)) = (
        raw.seq,
        raw.suite,
        raw.check_id,
        raw.name,
        raw.outcome,
        raw.duration_ms,
    ) else {
        return Err(Why::MissingField);
    };
    if !suites.contains(&suite) {
        return Err(Why::UnknownSuite);
    }
    if !OUTCOMES.contains(&outcome.as_str()) {
        return Err(Why::UnknownOutcome);
    }
    if check_id.is_empty() || name.is_empty() {
        return Err(Why::MissingField);
    }
    if check_id.chars().count() > MAX_CHECK_ID
        || name.chars().count() > MAX_NAME
        || raw.detail.as_ref().is_some_and(|d| d.len() > MAX_DETAIL)
    {
        return Err(Why::TextTooLong);
    }
    if !(0..=MAX_DURATION_MS).contains(&duration_ms) {
        return Err(Why::DurationOutOfRange);
    }
    let measurement = outcome == "measurement";
    let (value, unit, target) = if measurement {
        let (Some(value), Some(unit)) = (raw.value, raw.unit) else {
            return Err(Why::MissingField);
        };
        if !value.is_finite() || raw.target.is_some_and(|t| !t.is_finite()) {
            return Err(Why::NotFinite);
        }
        (Some(value), Some(unit), raw.target)
    } else {
        (None, None, None)
    };
    let bytes = check_id.len()
        + name.len()
        + raw.detail.as_ref().map_or(0, String::len)
        + unit.as_ref().map_or(0, String::len);
    Ok(Valid {
        seq,
        bytes,
        row: ResultRow {
            seq: 0,
            suite,
            check_id,
            name,
            outcome,
            duration_ms,
            detail: raw.detail,
            tried: None,
            value,
            unit,
            target,
            judged: false,
            source: extension.id.clone(),
        },
    })
}

/// Validates the rows an extension wrote. The kept rows are in `seq` order and numbered from
/// `first_seq`; `dropped` is grouped by reason, in the order of the reasons' text.
pub fn harvest(
    extension: &ExtensionRef,
    suites: &[String],
    raw: RawRows,
    first_seq: i64,
    budget: &mut HarvestBudget,
) -> Harvest {
    let mut counts: BTreeMap<&'static str, u64> = BTreeMap::new();
    let mut count_drop = |why: Why, count: u64| *counts.entry(why.reason()).or_default() += count;

    let mut rows = raw.rows;
    rows.sort_by_key(|row| row.seq);
    // A buffer that was not emptied returns rows again; they are neither stored nor counted twice.
    rows.retain(|row| !budget.buffered.contains(row));
    budget.buffered.extend(rows.iter().cloned());
    let mut kept: Vec<Valid> = Vec::new();
    for row in rows {
        let row = match valid(extension, suites, row) {
            Ok(row) => row,
            Err(why) => {
                count_drop(why, 1);
                continue;
            }
        };
        if !budget.seen_seq.insert(row.seq) {
            count_drop(Why::DuplicateSeq, 1);
        } else if budget.kept_rows >= MAX_ROWS {
            count_drop(Why::TooManyRows, 1);
        } else if row.bytes > MAX_BYTES.saturating_sub(budget.kept_bytes) {
            count_drop(Why::TooMuchText, 1);
        } else {
            budget.kept_rows += 1;
            budget.kept_bytes += row.bytes;
            kept.push(row);
        }
    }
    if raw.omitted > 0 {
        count_drop(Why::NotRead, raw.omitted);
    }
    Harvest {
        rows: kept
            .into_iter()
            .zip(first_seq..)
            .map(|(valid, seq)| ResultRow { seq, ..valid.row })
            .collect(),
        dropped: counts
            .into_iter()
            .map(|(reason, count)| DroppedRows {
                source: extension.id.clone(),
                count,
                reason: reason.to_owned(),
            })
            .collect(),
        unread: false,
    }
}

/// A failed check the app adds for something that went wrong around the extension's own rows.
fn failed(
    extension: &ExtensionRef,
    suite: &str,
    seq: i64,
    what: &str,
    tried: &str,
    seen: String,
    duration_ms: i64,
) -> ResultRow {
    ResultRow {
        seq,
        suite: suite.to_owned(),
        check_id: format!("{suite}.{what}"),
        name: format!("{}: {tried}", extension.name),
        outcome: "failed".to_owned(),
        duration_ms,
        detail: Some(seen),
        tried: Some(tried.to_owned()),
        value: None,
        unit: None,
        target: None,
        judged: false,
        source: extension.id.clone(),
    }
}

/// Runs one suite of an extension: calls it and reads and validates what it wrote. A frame that
/// does not start, or a call over its deadline, is a failed check after the results that were kept,
/// so the report says what failed and where it stopped without a second run (FR-015).
///
/// The caller shares one `budget` across every suite of this extension in the run. This function
/// leaves the extension buffer intact: the caller must persist the delivered rows to the core
/// result store before deleting the extension's rows with [`ExtensionBackend::delete_rows`].
#[allow(clippy::too_many_arguments)] // The inputs are the per-suite call and its shared run state.
pub async fn run_suite(
    backend: &dyn ExtensionBackend,
    extension: &ExtensionRef,
    suites: &[String],
    suite: &str,
    run_id: &str,
    deadline: Duration,
    first_seq: i64,
    budget: &mut HarvestBudget,
) -> Delivered {
    let started = Instant::now();
    let called = backend.call(run_id, suite, deadline).await;
    let elapsed = || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);

    let mut progress = None;
    let mut delivered = match backend.read_rows(run_id, READ_LIMIT).await {
        Ok(raw) => {
            if raw.omitted == 0 {
                progress = Some(raw.rows.iter().max_by_key(|row| row.seq).map(|row| {
                    row.check_id
                        .clone()
                        .or_else(|| row.seq.map(|seq| format!("seq {seq}")))
                        .unwrap_or_else(|| "the last returned result".to_owned())
                }));
            }
            harvest(extension, suites, raw, first_seq, budget)
        }
        Err(error) => Harvest {
            rows: vec![failed(
                extension,
                suite,
                first_seq,
                "read",
                "read the results the extension wrote",
                error,
                elapsed(),
            )],
            dropped: Vec::new(),
            unread: true,
        },
    };
    let next = |delivered: &Harvest| first_seq + i64::try_from(delivered.rows.len()).unwrap_or(0);

    if let Err(failure) = called {
        let (what, tried, seen) = match failure.kind {
            FailureKind::NotStarted => {
                ("frame", "start the frame of the extension", failure.message)
            }
            FailureKind::TimedOut => {
                let stopped = match progress.as_ref() {
                    Some(Some(id)) => format!("after the result {id}"),
                    Some(None) => "before its first result".to_owned(),
                    None => "at an unknown point (the result buffer was incomplete)".to_owned(),
                };
                (
                    "deadline",
                    "run the suite inside its deadline",
                    format!(
                        "did not finish within {} ms; it stopped {stopped}",
                        deadline.as_millis()
                    ),
                )
            }
            FailureKind::Failed => ("call", "call the suite of the extension", failure.message),
        };
        let row = failed(
            extension,
            suite,
            next(&delivered),
            what,
            tried,
            seen,
            elapsed(),
        );
        delivered.rows.push(row);
    }

    delivered
}
