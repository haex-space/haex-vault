//! The report of a run (spec 111 `contracts/report-schema.md`, version 1): one JSON document and a
//! text rendering of the same content for people.
//!
//! Built from typed structs only: no field holds an entry, a password, a key or other content of
//! the vault, and there is no free-form map (FR-013). The log lines are those the diagnostic log
//! sink wrote while the run lasted (R9); the sink writes no vault content (spec 098 FR-009).

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sysinfo::System;
use ts_rs::TS;

use super::runner::Summary;
use super::store::{ResultRow, RunRow};
use crate::diagnostic_log::lines::{read_folder, LogRecord};
use crate::error::{HaexError, Result};

/// The version of the report file; the merge script reads this one only.
pub const SCHEMA: u8 = 1;

/// What the device is, as far as the report says (R11): typed fields only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct Environment {
    pub os: String,
    pub os_version: String,
    pub arch: String,
    pub web_view: String,
    pub web_view_version: String,
    pub app_version: String,
    pub device_model: Option<String>,
    #[ts(type = "number")]
    pub memory_bytes: u64,
    #[ts(type = "number")]
    pub free_bytes: u64,
    pub reference_device: bool,
}

impl Environment {
    /// The environment of this device now. `device_model` is what the platform says it is (only
    /// Android knows), `free_bytes` the free space of the disk the vault lies on.
    pub fn current(device_model: Option<String>, free_bytes: u64, reference_device: bool) -> Self {
        let mut system = System::new();
        system.refresh_memory();
        Self {
            os: std::env::consts::OS.to_owned(),
            os_version: System::os_version().unwrap_or_default(),
            arch: std::env::consts::ARCH.to_owned(),
            web_view: web_view_name().to_owned(),
            web_view_version: tauri::webview_version().unwrap_or_else(|_| "unknown".to_owned()),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            device_model,
            memory_bytes: system.total_memory(),
            free_bytes,
            reference_device,
        }
    }
}

const fn web_view_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "WebView2"
    } else if cfg!(target_os = "macos") || cfg!(target_os = "ios") {
        "WKWebView"
    } else if cfg!(target_os = "android") {
        "Android System WebView"
    } else {
        "WebKitGTK"
    }
}

/// One check as the report shows it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct ReportResult {
    pub suite: String,
    pub check_id: String,
    pub name: String,
    /// `passed`, `failed`, `skipped`, `notApplicable` or `measurement`.
    pub outcome: String,
    #[ts(type = "number")]
    pub duration_ms: i64,
    pub detail: Option<String>,
    /// For a failure: what was tried.
    pub tried: Option<String>,
    pub value: Option<f64>,
    pub unit: Option<String>,
    pub target: Option<f64>,
    /// Only for a measurement: whether it counted against the target (a reference device).
    pub judged: Option<bool>,
    /// `app`, or the extension that delivered the result.
    pub source: String,
    pub source_name: Option<String>,
}

/// Rows of an extension that the limits dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct DroppedRows {
    pub source: String,
    #[ts(type = "number")]
    pub count: u64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct Report {
    pub schema: u8,
    pub run_id: String,
    /// `published` or `custom`.
    pub vault_kind: String,
    /// RFC 3339, UTC.
    pub started_at: String,
    pub ended_at: String,
    /// `done`, `stopped` or `interrupted`.
    pub state: String,
    pub summary: Summary,
    pub environment: Environment,
    pub results: Vec<ReportResult>,
    pub dropped_rows: Vec<DroppedRows>,
    pub log_lines: Vec<String>,
}

fn stamp(ms: i64) -> Result<String> {
    Timestamp::from_millisecond(ms)
        .map(|at| at.to_string())
        .map_err(|error| HaexError::InvalidInput {
            reason: format!("a time of the run is out of range: {error}"),
        })
}

fn count(results: &[ResultRow]) -> Summary {
    let mut summary = Summary::default();
    for row in results {
        match row.outcome.as_str() {
            "passed" => summary.passed += 1,
            "failed" => summary.failed += 1,
            "skipped" => summary.skipped += 1,
            "not_applicable" => summary.not_applicable += 1,
            "measurement" => summary.measurements += 1,
            _ => {}
        }
    }
    summary
}

pub(crate) fn result_of(row: &ResultRow) -> ReportResult {
    let outcome = match row.outcome.as_str() {
        "not_applicable" => "notApplicable",
        other => other,
    };
    ReportResult {
        suite: row.suite.clone(),
        check_id: row.check_id.clone(),
        name: row.name.clone(),
        outcome: outcome.to_owned(),
        duration_ms: row.duration_ms,
        detail: row.detail.clone(),
        tried: row.tried.clone(),
        value: row.value,
        unit: row.unit.clone(),
        target: row.target,
        judged: (row.value.is_some() || row.unit.is_some() || row.target.is_some() || row.judged)
            .then_some(row.judged),
        source: row.source.clone(),
        source_name: None,
    }
}

/// The report of a finished run. A run that stored no environment (it was interrupted) takes
/// `current`, the environment of this device, which is the one it ran on. A run that has not ended
/// has no report yet.
pub fn build(
    run: &RunRow,
    results: &[ResultRow],
    current: &Environment,
    log_lines: Vec<String>,
) -> Result<Report> {
    let Some(ended_at_ms) = run.ended_at_ms else {
        return Err(HaexError::InvalidInput {
            reason: format!("the run {} has not ended", run.run_id),
        });
    };
    let mut summary: Summary = run
        .summary_json
        .as_deref()
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_else(|| count(results));
    // The rows the limits dropped belong to the report's own list, not to the counts.
    let dropped_rows = summary.dropped.take().unwrap_or_default();
    let environment = run
        .environment_json
        .as_deref()
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_else(|| current.clone());
    Ok(Report {
        schema: SCHEMA,
        run_id: run.run_id.clone(),
        vault_kind: run.vault_kind.clone(),
        started_at: stamp(run.started_at_ms)?,
        ended_at: stamp(ended_at_ms)?,
        state: run.state.clone(),
        summary,
        environment,
        results: results.iter().map(result_of).collect(),
        dropped_rows,
        log_lines,
    })
}

/// The JSON document of the report.
pub fn to_json(report: &Report) -> Result<String> {
    serde_json::to_string_pretty(report).map_err(|error| HaexError::InvalidInput {
        reason: format!("the report cannot be written: {error}"),
    })
}

fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

fn line_of(result: &ReportResult) -> String {
    let mut line = format!(
        "{} ({}) {} ms",
        result.name, result.check_id, result.duration_ms
    );
    if result.source != "app" {
        let _ = write!(line, " from {}", result.source);
    }
    if let (Some(value), Some(unit)) = (result.value, &result.unit) {
        let _ = write!(line, ": {value} {unit}");
        if let Some(target) = result.target {
            let counted = if result.judged == Some(true) {
                "counted"
            } else {
                "not counted"
            };
            let _ = write!(line, " (target {target} {unit}, {counted})");
        }
    }
    line
}

/// The text rendering: the environment, then the failed checks with what was tried and seen, then
/// the rest, then what the limits dropped from extensions, then the log lines.
pub fn to_text(report: &Report) -> String {
    let env = &report.environment;
    let s = &report.summary;
    let mut text = format!(
        "Self-test {} ({}, schema {})\nStarted {}, ended {}, state {}\n\
         {} passed, {} failed, {} skipped, {} not applicable, {} measurements\n",
        report.run_id,
        report.vault_kind,
        report.schema,
        report.started_at,
        report.ended_at,
        report.state,
        s.passed,
        s.failed,
        s.skipped,
        s.not_applicable,
        s.measurements,
    );
    let _ = write!(
        text,
        "\nEnvironment\n  {} {} ({})\n  web view: {} {}\n  app: {}\n  device: {}\n  memory: {}, free: {}\n  reference device: {}\n",
        env.os,
        env.os_version,
        env.arch,
        env.web_view,
        env.web_view_version,
        env.app_version,
        env.device_model.as_deref().unwrap_or("unknown"),
        gib(env.memory_bytes),
        gib(env.free_bytes),
        if env.reference_device { "yes" } else { "no" },
    );
    let (failed, rest): (Vec<_>, Vec<_>) = report
        .results
        .iter()
        .partition(|result| result.outcome == "failed");
    text.push_str("\nFailed checks\n");
    if failed.is_empty() {
        text.push_str("  none\n");
    }
    for result in failed {
        let _ = writeln!(text, "  FAILED {}", line_of(result));
        if let Some(tried) = &result.tried {
            let _ = writeln!(text, "    tried: {tried}");
        }
        if let Some(seen) = &result.detail {
            let _ = writeln!(text, "    seen: {seen}");
        }
    }
    text.push_str("\nOther checks\n");
    for result in rest {
        let _ = write!(text, "  {} {}", result.outcome, line_of(result));
        if let Some(detail) = &result.detail {
            let _ = write!(text, " - {detail}");
        }
        text.push('\n');
    }
    if !report.dropped_rows.is_empty() {
        text.push_str("\nDropped rows\n");
        for dropped in &report.dropped_rows {
            let _ = writeln!(
                text,
                "  {} from {}: {}",
                dropped.count, dropped.source, dropped.reason
            );
        }
    }
    text.push_str("\nLog\n");
    for line in &report.log_lines {
        let _ = writeln!(text, "  {line}");
    }
    text
}

fn render(record: &LogRecord) -> String {
    let at = Timestamp::from_millisecond(record.at_ms)
        .map_or_else(|_| record.at_ms.to_string(), |at| at.to_string());
    format!("{at} {} {} {}", record.level, record.origin, record.message)
}

/// The lines of the diagnostic log in `folder` that belong to a run: those written between its
/// start and end, and those that carry its id (R9).
pub fn log_lines(folder: &Path, run_id: &str, from_ms: i64, to_ms: i64) -> io::Result<Vec<String>> {
    Ok(read_folder(folder)?
        .iter()
        .filter(|record| {
            (from_ms..=to_ms).contains(&record.at_ms) || record.message.contains(run_id)
        })
        .map(render)
        .collect())
}
