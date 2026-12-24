//! The suites of extensions inside a run (spec 111 T046, contracts/test-extension.md).
//!
//! They run after the app's own suites, one call per suite. Each suite is checked before it starts
//! the way every check of the app is: a stop request or developer mode switched off ends the run,
//! and the suites that did not run are recorded as skipped, so the report shows what was left out.

use std::sync::Arc;
use std::time::Duration;

use super::extension_suite::{run_suite, ExtensionBackend, ExtensionRef, Harvest, HarvestBudget};
use super::guard::Running;
use super::report::DroppedRows;
use super::run_log::{tag, TARGET};
use super::runner::{judge, RunHost, RunPlan, Summary, Walk, PERSON_NOTE, STOPPED_NOTE};
use super::store::ResultRow;
use super::suite::Outcome;
use crate::error::Result;

/// An extension that delivers suites in this run.
pub struct ExtensionPlan {
    pub extension: ExtensionRef,
    /// The ids of the suites it declares, in the order they run.
    pub suites: Vec<String>,
    pub backend: Arc<dyn ExtensionBackend>,
    /// How long one suite may take.
    pub deadline: Duration,
}

/// Runs every suite of every extension of `plan`, and records what they delivered.
pub(super) async fn walk_extensions(
    host: &dyn RunHost,
    plan: &RunPlan<'_>,
    running: &Running<'_>,
    walk: &mut Walk,
) -> Result<()> {
    for extension in plan.extensions {
        // The limits on rows and text hold for all suites of an extension in the run together.
        let mut budget = HarvestBudget::default();
        for (place, suite) in extension.suites.iter().enumerate() {
            if !walk.stopped && running.stop_requested() {
                walk.stopped = true;
                walk.note = Some(PERSON_NOTE);
            } else if !walk.stopped && !host.developer_mode().await {
                walk.stopped = true;
                walk.note = Some(STOPPED_NOTE);
            }
            let first_seq = walk.seq + 1;
            let called = !walk.stopped;
            let mut delivered = if called {
                // A row may name this suite or one called before it: a buffer that could not be
                // read stays for the next suite. A row of a suite not called yet is dropped.
                run_suite(
                    &*extension.backend,
                    &extension.extension,
                    &extension.suites[..=place],
                    suite,
                    &plan.run_id,
                    extension.deadline,
                    first_seq,
                    &mut budget,
                )
                .await
            } else {
                let reason = walk.note.unwrap_or(STOPPED_NOTE);
                Harvest {
                    rows: vec![skipped(&extension.extension, suite, first_seq, reason)],
                    dropped: Vec::new(),
                    unread: false,
                }
            };
            // Before the first write that can fail, so the run keeps the counts.
            for dropped in std::mem::take(&mut delivered.dropped) {
                add_dropped(&mut walk.dropped, dropped);
            }
            for row in &mut delivered.rows {
                judge_row(row, plan.reference_device);
                host.record(&plan.run_id, row).await?;
                walk.seq = row.seq;
                count_row(&mut walk.summary, &row.outcome);
            }
            // Only a buffer that was read and whose results are stored may go. If it stays, the
            // next suite reads it again, and the budget skips the rows it has already seen.
            if called && !delivered.unread {
                match extension.backend.delete_rows(&plan.run_id).await {
                    Ok(()) => budget.buffer_emptied(),
                    Err(error) => log::warn!(
                        target: TARGET,
                        "{} the results of {} stay in its table: {error}",
                        tag(&plan.run_id),
                        extension.extension.id
                    ),
                }
            }
            log::info!(
                target: TARGET,
                "{} suite {suite} of {}: {} results",
                tag(&plan.run_id),
                extension.extension.id,
                delivered.rows.len()
            );
        }
    }
    Ok(())
}

/// A suite that did not run because the run stopped: one skipped result for the whole suite, since
/// the checks inside it are the extension's own.
fn skipped(extension: &ExtensionRef, suite: &str, seq: i64, reason: &str) -> ResultRow {
    ResultRow {
        seq,
        suite: suite.to_owned(),
        check_id: format!("{suite}.run"),
        name: format!("{}: suite {suite}", extension.name),
        outcome: "skipped".to_owned(),
        duration_ms: 0,
        detail: Some(reason.to_owned()),
        tried: None,
        value: None,
        unit: None,
        target: None,
        judged: false,
        source: extension.id.clone(),
    }
}

/// The rule of the app's own measurements (R15) for a row of an extension.
fn judge_row(row: &mut ResultRow, reference_device: bool) {
    let (Some(value), Some(unit), Some(target)) = (row.value, row.unit.as_deref(), row.target)
    else {
        return;
    };
    let measurement = Outcome::Measurement {
        value,
        unit: unit.to_owned(),
        target: Some(target),
    };
    let (outcome, _, judged) = judge(measurement, reference_device);
    row.outcome = outcome.name().to_owned();
    row.judged = judged;
    if let Outcome::Failed { tried, seen } = outcome {
        row.tried = Some(tried);
        row.detail = Some(match row.detail.take() {
            Some(detail) => format!("{seen}; {detail}"),
            None => seen,
        });
    }
}

fn count_row(summary: &mut Summary, outcome: &str) {
    match outcome {
        "passed" => summary.passed += 1,
        "failed" => summary.failed += 1,
        "skipped" => summary.skipped += 1,
        "not_applicable" => summary.not_applicable += 1,
        "measurement" => summary.measurements += 1,
        _ => {}
    }
}

/// Adds `dropped` to the list, joining it with an entry of the same extension and reason.
fn add_dropped(list: &mut Vec<DroppedRows>, dropped: DroppedRows) {
    match list
        .iter_mut()
        .find(|d| d.source == dropped.source && d.reason == dropped.reason)
    {
        Some(same) => same.count += dropped.count,
        None => list.push(dropped),
    }
}
