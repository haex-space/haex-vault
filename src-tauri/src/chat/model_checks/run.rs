//! The run of the checks (spec 113, research R2 to R4): each check is one request through
//! `ProviderAdapter::stream_chat`, drained by the evaluation's one-step helper, and each finished check
//! goes to the sink at once, so a run that is cut off keeps what it had.

use std::time::{Duration, Instant};

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use super::requests;
use super::store::{Check, CheckRow, FailureKind, Status, Versions};
use super::verdict::{self, Verdict};
use crate::adapters::types::{ChatRequest, ToolTemplateProbe};
use crate::adapters::ProviderAdapter;
use crate::chat::eval::runner::{ask, Answer, EvalError};
use crate::chat::turn::now_ms;

/// How long and how late the checks may run. One budget for the whole run (FR-003) and a deadline for
/// each request, so a request that never returns ends as `error` and does not block every later load.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub budget: Duration,
    /// A check is not started with less time than this left: it would only be cut off.
    pub min_start: Duration,
    /// How long one request may take. Shorter than the budget, so a request that does not return
    /// reaches its own deadline first.
    pub check_deadline: Duration,
}

impl Limits {
    pub const PRODUCTION: Limits = Limits {
        budget: Duration::from_secs(120),
        min_start: Duration::from_secs(4),
        check_deadline: Duration::from_secs(90),
    };
}

/// What the rows of a run say about the model they belong to.
pub struct RunContext<'a> {
    pub model_id: &'a str,
    pub file_sha256: &'a str,
    pub versions: Versions,
    /// The output format of the engine for this model, for the log.
    pub format: Option<&'static str>,
}

/// Why a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEnd {
    /// Every asked check has a row.
    Finished,
    /// The person skipped the wait.
    Skipped,
    /// The budget ended before every check had a row.
    Budget,
}

/// Where a finished check goes. The app writes it to the vault; a test keeps it.
#[async_trait]
pub trait RowSink: Sync {
    async fn put(&self, row: CheckRow);
}

fn row(
    ctx: &RunContext<'_>,
    check: Check,
    status: Status,
    failure_kind: Option<FailureKind>,
    matched_marker: Option<&str>,
    duration: Duration,
    completion_tokens: Option<usize>,
) -> CheckRow {
    CheckRow {
        model_id: ctx.model_id.to_owned(),
        check,
        status,
        failure_kind,
        matched_marker: matched_marker.map(str::to_owned),
        duration_ms: u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
        completion_tokens: completion_tokens.and_then(|t| u32::try_from(t).ok()),
        file_sha256: ctx.file_sha256.to_owned(),
        versions: ctx.versions,
        finished_at: now_ms(),
    }
}

/// One line of the diagnostic log for a finished check (contracts/model-checks.md). It names the marker
/// a leak matched and never the answer (SC-006).
pub fn log_line(ctx: &RunContext<'_>, row: &CheckRow) -> String {
    format!(
        "model-check model={} format={} check={} status={} kind={} marker={} ms={} suite={} support={}",
        ctx.model_id,
        ctx.format.unwrap_or("-"),
        row.check.as_str(),
        row.status.as_str(),
        row.failure_kind.map_or("-", FailureKind::as_str),
        row.matched_marker.as_deref().unwrap_or("-"),
        row.duration_ms,
        row.versions.suite,
        row.versions.support,
    )
}

/// The log line of a run that ended early.
pub fn end_line(model_id: &str, end: RunEnd, finished: usize, missing: usize) -> Option<String> {
    let ended = match end {
        RunEnd::Finished => return None,
        RunEnd::Skipped => "skipped",
        RunEnd::Budget => "budget",
    };
    Some(format!(
        "model-check model={model_id} ended={ended} finished={finished} missing={missing}"
    ))
}

/// Asks the `missing` checks in order and hands each finished one to `sink`. A check that is cut off by
/// "Skip" or by the budget has no row. Dropping this future (the vault closes) ends the run at once.
pub async fn run_checks(
    adapter: &dyn ProviderAdapter,
    ctx: &RunContext<'_>,
    missing: &[Check],
    sink: &dyn RowSink,
    skip: &CancellationToken,
    limits: Limits,
) -> RunEnd {
    let begun = Instant::now();
    let ignores_tools = adapter.probe_tool_template().await == ToolTemplateProbe::IgnoresTools;
    for &check in missing {
        let Some(Spec { request, judge }) = spec(check) else {
            continue;
        };
        if skip.is_cancelled() {
            return RunEnd::Skipped;
        }
        let remaining = limits.budget.saturating_sub(begun.elapsed());
        if remaining.is_zero() || remaining < limits.min_start {
            return RunEnd::Budget;
        }
        let done = if ignores_tools && requests::needs_tools(check) {
            row(
                ctx,
                check,
                Status::Skipped,
                None,
                None,
                Duration::ZERO,
                None,
            )
        } else {
            let started = Instant::now();
            let wait = remaining.min(limits.check_deadline);
            let outcome =
                tokio::time::timeout(wait, ask(adapter, request, check.as_str(), skip)).await;
            match outcome {
                // The shared budget ran out first: the check is not finished and has no row.
                Err(_elapsed) if remaining <= limits.check_deadline => return RunEnd::Budget,
                // The request's own deadline passed: a finished `error`, the model is not blamed.
                Err(_elapsed) => row(
                    ctx,
                    check,
                    Status::Error,
                    None,
                    None,
                    started.elapsed(),
                    None,
                ),
                Ok(Err(EvalError::Cancelled)) => return RunEnd::Skipped,
                // An engine error is no evidence about the model's output format.
                Ok(Err(EvalError::Model { .. })) => row(
                    ctx,
                    check,
                    Status::Error,
                    None,
                    None,
                    started.elapsed(),
                    None,
                ),
                Ok(Ok(answer)) => {
                    let verdict = judge(&answer);
                    // The engine's own time of the request when it reports one, else the one measured here.
                    let took = match answer.total_ms {
                        0 => started.elapsed(),
                        ms => Duration::from_millis(ms),
                    };
                    row(
                        ctx,
                        check,
                        verdict.status,
                        verdict.failure_kind,
                        verdict.marker,
                        took,
                        answer.completion_tokens,
                    )
                }
            }
        };
        log::info!("{}", log_line(ctx, &done));
        sink.put(done).await;
    }
    RunEnd::Finished
}

/// What a check asks and how its answer is judged.
struct Spec {
    request: ChatRequest,
    judge: fn(&Answer) -> Verdict,
}

/// The spec of `check`, or `None` for a check this build does not ask.
fn spec(check: Check) -> Option<Spec> {
    match check {
        Check::ToolCall => Some(Spec {
            request: requests::tool_call(),
            judge: verdict::tool_call,
        }),
        Check::ToolRoundTrip | Check::ThinkingOff | Check::ThinkingOn => None,
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod run_tests;
