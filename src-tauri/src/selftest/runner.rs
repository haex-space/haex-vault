//! The run engine (spec 111 R5): walks the checks in order, skips what depends on something that
//! did not pass, stops a check at its deadline, turns a measurement into a verdict on a reference
//! device (R15) and writes each result as it arrives.
//!
//! The runner knows the vault and the window only through [`RunHost`], so it is tested without
//! either. The order of a start is fixed: the gate first, then the one-run guard, then the first
//! row is written. A refused start leaves no trace.

use std::collections::HashSet;
use std::time::Instant;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::eligibility::{Eligibility, Refusal};
use super::guard::{RunGuard, Running};
use super::report::DroppedRows;
use super::run_log::{tag, TARGET};
use super::runner_extensions::{walk_extensions, ExtensionPlan};
use super::store::{NewRun, ResultRow, RunEnd};
use super::suite::{Check, Outcome, Progress, Suite};
use super::sync_digest::SyncDigest;
use crate::diagnostic_log::now_ms;
use crate::error::{HaexError, Result};

/// What the runner needs from the world around it.
#[async_trait]
pub trait RunHost: Send + Sync {
    /// Whether developer mode is on now; asked before every check.
    async fn developer_mode(&self) -> bool;
    /// The answer of the gate.
    async fn eligibility(&self) -> Result<Eligibility>;
    /// Writes the run in state `running`.
    async fn begin(&self, run: &NewRun) -> Result<()>;
    /// Stores one result and tells the page.
    async fn record(&self, run_id: &str, row: &ResultRow) -> Result<()>;
    /// Writes how the run ended, gives the guard back and only then tells the page, which asks
    /// at once whether a run is active.
    async fn finish(&self, run_id: &str, end: &RunEnd, running: Running<'_>) -> Result<()>;
    /// The digest of what the sync would send now ([`super::sync_digest`]).
    async fn sync_digest(&self) -> Result<SyncDigest>;
}

/// What to run.
pub struct RunPlan<'a> {
    pub run_id: String,
    /// `published` or `custom`.
    pub vault_kind: String,
    pub suites: &'a [Suite],
    /// Whether this device is marked as a reference device.
    pub reference_device: bool,
    /// Extensions that deliver suites; they run after the app's own.
    pub extensions: &'a [ExtensionPlan],
}

/// Counts per outcome; stored as `summary_json` and shown in the report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct Summary {
    pub passed: u32,
    pub failed: u32,
    pub skipped: u32,
    pub not_applicable: u32,
    pub measurements: u32,
    /// Why the run ended early, when it did.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub note: Option<String>,
    /// Rows of an extension that the limits dropped, with the reason; stored with the run, shown by
    /// the report as its own list. `None` when nothing was dropped.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    #[ts(type = "Array<import(\"./DroppedRows.js\").DroppedRows>")]
    pub dropped: Option<Vec<DroppedRows>>,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    /// `done` or `stopped`.
    pub state: &'static str,
    pub summary: Summary,
}

pub(super) const STOPPED_NOTE: &str = "developer mode was switched off during the run";
pub(super) const PERSON_NOTE: &str = "stopped by the person";

/// A run the gate and the guard let in, with the digest of what syncs taken before anything is
/// written. Holds the guard until it is dropped.
pub struct Admitted<'g> {
    running: Running<'g>,
    digest_before: SyncDigest,
}

/// Lets a run in: the gate must say yes, no other run may hold `guard`, and the vault must be
/// scannable (a vault that cannot be scanned proves nothing). Nothing is written when it refuses,
/// and the guard is held only by the returned [`Admitted`]. Every refusal comes back here, before
/// a run is started in the background, so the caller can return it at once.
pub async fn admit<'g>(
    host: &dyn RunHost,
    guard: &'g RunGuard,
    run_id: &str,
) -> Result<Admitted<'g>> {
    match host.eligibility().await? {
        Eligibility::Published | Eligibility::Declared => {}
        Eligibility::Refused(Refusal::DeveloperModeOff) => {
            return Err(refused("developer mode is off"))
        }
        Eligibility::Refused(Refusal::ClassificationPending) => {
            return Err(refused("the vault identity is still being checked"))
        }
        Eligibility::Refused(Refusal::NotATestVault) => {
            return Err(refused("this vault is not a test vault"))
        }
    }
    let running = guard.begin(run_id)?;
    let digest_before = host.sync_digest().await?;
    Ok(Admitted {
        running,
        digest_before,
    })
}

/// Runs `plan` to its end. Refused with the reason when the gate says no or another run holds
/// `guard`; nothing is written then.
pub async fn start(host: &dyn RunHost, guard: &RunGuard, plan: RunPlan<'_>) -> Result<RunResult> {
    let running = admit(host, guard, &plan.run_id).await?;
    run(host, running, plan).await
}

/// Runs an admitted `plan` to its end and gives the guard back.
pub async fn run(
    host: &dyn RunHost,
    admitted: Admitted<'_>,
    plan: RunPlan<'_>,
) -> Result<RunResult> {
    let Admitted {
        running,
        digest_before,
    } = admitted;
    let tag = tag(&plan.run_id);
    log::info!(target: TARGET, "{tag} started, vault {}, reference device {}", plan.vault_kind, plan.reference_device);
    host.begin(&NewRun {
        run_id: plan.run_id.clone(),
        started_at_ms: now_ms(),
        vault_kind: plan.vault_kind.clone(),
    })
    .await?;

    let mut walk = Walk::default();
    let mut outcome = walk_checks(host, &plan, &running, &mut walk).await;
    if outcome.is_ok() {
        outcome = walk_extensions(host, &plan, &running, &mut walk).await;
    }
    if let Err(error) = prove_nothing_synced(host, &plan, &mut walk, digest_before).await {
        outcome = outcome.and(Err(error));
    }
    // The run is finished even when a result could not be stored; the error is returned after.
    let state = if walk.stopped || outcome.is_err() {
        "stopped"
    } else {
        "done"
    };
    let mut summary = walk.summary;
    if !walk.dropped.is_empty() {
        summary.dropped = Some(walk.dropped);
    }
    if walk.stopped {
        summary.note = Some(walk.note.unwrap_or(STOPPED_NOTE).to_owned());
    }
    let summary_json = serde_json::to_string(&summary).ok();
    log::info!(target: TARGET, "{tag} ended {state}: {} passed, {} failed", summary.passed, summary.failed);
    host.finish(
        &plan.run_id,
        &RunEnd {
            ended_at_ms: now_ms(),
            state: state.to_owned(),
            summary_json,
            environment_json: None,
        },
        running,
    )
    .await?;
    outcome?;
    Ok(RunResult { state, summary })
}

fn refused(reason: &str) -> HaexError {
    HaexError::InvalidInput {
        reason: format!("the self-test cannot start: {reason}"),
    }
}

#[derive(Default)]
pub(super) struct Walk {
    pub(super) summary: Summary,
    pub(super) stopped: bool,
    /// Why the run stopped.
    pub(super) note: Option<&'static str>,
    pub(super) seq: i64,
    /// Ids of the checks that passed or were measured: what a dependant may rely on.
    sound: HashSet<&'static str>,
    /// What the limits dropped from the rows of extensions.
    pub(super) dropped: Vec<DroppedRows>,
}

/// The result that stands for the proof of SC-009; it is recorded only when the proof fails.
const PROOF_SUITE: &str = "sync-proof";
const PROOF_CHECK: &str = "sync-proof.nothing-synced";
const PROOF_NAME: &str = "The run left what syncs unchanged";

/// Compares the digest of what the sync would send with the one taken before the run. A cell
/// written since, or a vault that cannot be scanned any more, is a failed result: a check wrote to a
/// table that syncs, or nothing can show that it did not.
async fn prove_nothing_synced(
    host: &dyn RunHost,
    plan: &RunPlan<'_>,
    walk: &mut Walk,
    before: SyncDigest,
) -> Result<()> {
    let seen = match host.sync_digest().await {
        Ok(after) => {
            let tables = Vec::from_iter(after.tables_written_since(&before)).join(", ");
            match after.written_since(&before) {
                0 => return Ok(()),
                1 => format!("1 cell that syncs was written during the run, in {tables}"),
                written => {
                    format!("{written} cells that sync were written during the run, in {tables}")
                }
            }
        }
        Err(error) => format!("the vault could not be scanned after the run: {error}"),
    };
    let tried =
        "compared the cells this device wrote that the sync would send, before and after the run"
            .to_owned();
    let seq = walk.seq + 1;
    let row = ResultRow {
        seq,
        suite: PROOF_SUITE.to_owned(),
        check_id: PROOF_CHECK.to_owned(),
        name: PROOF_NAME.to_owned(),
        outcome: "failed".to_owned(),
        duration_ms: 0,
        detail: Some(seen.clone()),
        tried: Some(tried.clone()),
        value: None,
        unit: None,
        target: None,
        judged: false,
        source: "app".to_owned(),
    };
    host.record(&plan.run_id, &row).await?;
    walk.seq = seq;
    count(&mut walk.summary, &Outcome::Failed { tried, seen });
    log::warn!(target: TARGET, "{} {PROOF_CHECK} failed", tag(&plan.run_id));
    Ok(())
}

async fn walk_checks(
    host: &dyn RunHost,
    plan: &RunPlan<'_>,
    running: &Running<'_>,
    walk: &mut Walk,
) -> Result<()> {
    for suite in plan.suites {
        for check in &suite.checks {
            if !walk.stopped && running.stop_requested() {
                walk.stopped = true;
                walk.note = Some(PERSON_NOTE);
            } else if !walk.stopped && !host.developer_mode().await {
                walk.stopped = true;
                walk.note = Some(STOPPED_NOTE);
            }
            let (outcome, measure, judged, duration_ms) = if walk.stopped {
                (
                    Outcome::Skipped {
                        reason: walk.note.unwrap_or(STOPPED_NOTE).to_owned(),
                    },
                    None,
                    false,
                    0,
                )
            } else if let Some(dependency) = check
                .depends_on
                .iter()
                .find(|id| !walk.sound.contains(**id))
            {
                (
                    Outcome::Skipped {
                        reason: format!("{dependency} did not pass"),
                    },
                    None,
                    false,
                    0,
                )
            } else {
                let started = Instant::now();
                let outcome = run_check(check).await;
                let duration_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
                let (outcome, measure, judged) = judge(outcome, plan.reference_device);
                (outcome, measure, judged, duration_ms)
            };
            let seq = walk.seq + 1;
            let row = row_of(seq, suite, check, &outcome, measure, judged, duration_ms);
            host.record(&plan.run_id, &row).await?;
            walk.seq = seq;
            if matches!(
                outcome,
                Outcome::Passed | Outcome::PassedWithDetail { .. } | Outcome::Measurement { .. }
            ) {
                walk.sound.insert(check.id);
            }
            count(&mut walk.summary, &outcome);
            log::info!(
                target: TARGET,
                "{} {} {} in {duration_ms} ms",
                tag(&plan.run_id),
                check.id,
                outcome.name()
            );
        }
    }
    Ok(())
}

/// Runs one check, and stops it at its deadline.
async fn run_check(check: &Check) -> Outcome {
    let progress = Progress::default();
    match tokio::time::timeout(check.deadline, (check.run)(progress.clone())).await {
        Ok(outcome) => outcome,
        Err(_) => Outcome::Failed {
            tried: check.name.to_owned(),
            seen: format!(
                "did not finish within {} ms; stopped at: {}",
                check.deadline.as_millis(),
                progress
                    .last()
                    .unwrap_or_else(|| "before its first step".to_owned())
            ),
        },
    }
}

/// A measurement that has a target is judged on a reference device: within the target passes, over
/// it fails. Anywhere else it stays a measurement. The value, the unit and the target stay with a
/// judged result, so the report can show them.
pub(super) fn judge(outcome: Outcome, reference_device: bool) -> (Outcome, Option<Measure>, bool) {
    let Outcome::Measurement {
        value,
        unit,
        target,
    } = outcome
    else {
        return (outcome, None, false);
    };
    let measure = Measure {
        value,
        unit: unit.clone(),
        target,
    };
    match (reference_device, target) {
        (true, Some(target)) if value <= target => (Outcome::Passed, Some(measure), true),
        (true, Some(target)) => (
            Outcome::Failed {
                tried: format!("measured in {unit}"),
                seen: format!("{value} {unit}, the target is {target} {unit}"),
            },
            Some(measure),
            true,
        ),
        _ => (
            Outcome::Measurement {
                value,
                unit,
                target,
            },
            Some(measure),
            false,
        ),
    }
}

pub(super) struct Measure {
    value: f64,
    unit: String,
    target: Option<f64>,
}

pub(super) fn count(summary: &mut Summary, outcome: &Outcome) {
    match outcome {
        Outcome::Passed | Outcome::PassedWithDetail { .. } => summary.passed += 1,
        Outcome::Failed { .. } => summary.failed += 1,
        Outcome::Skipped { .. } => summary.skipped += 1,
        Outcome::NotApplicable { .. } => summary.not_applicable += 1,
        Outcome::Measurement { .. } => summary.measurements += 1,
    }
}

fn row_of(
    seq: i64,
    suite: &Suite,
    check: &Check,
    outcome: &Outcome,
    measure: Option<Measure>,
    judged: bool,
    duration_ms: i64,
) -> ResultRow {
    let (detail, tried) = match outcome {
        Outcome::Passed => (None, None),
        Outcome::PassedWithDetail { detail } => (Some(detail.clone()), None),
        Outcome::Measurement { .. } => (None, None),
        Outcome::Failed { tried, seen } => (Some(seen.clone()), Some(tried.clone())),
        Outcome::Skipped { reason } | Outcome::NotApplicable { reason } => {
            (Some(reason.clone()), None)
        }
    };
    ResultRow {
        seq,
        suite: suite.id.to_owned(),
        check_id: check.id.to_owned(),
        name: check.name.to_owned(),
        outcome: outcome.name().to_owned(),
        duration_ms,
        detail,
        tried,
        value: measure.as_ref().map(|m| m.value),
        unit: measure.as_ref().map(|m| m.unit.clone()),
        target: measure.and_then(|m| m.target),
        judged,
        source: "app".to_owned(),
    }
}
