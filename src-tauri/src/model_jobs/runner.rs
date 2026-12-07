//! The run of a job (spec 055 T027, T039, T041, T043; change of 2026-11-14): its steps in order, each
//! step goes to one model, asked once. haex-vault never tries another model on its own: when that model
//! gives nothing the guard and the format accept, or cannot be asked at all (the default model
//! cannot take the step, or is no longer available), the user is asked which other model takes the
//! step (`replacement`) and that model is asked once in turn. A
//! step with `from` gets the selected part of an earlier step's result as text. The request carries
//! no tools (FR-026); the instruction is the system prompt, the images are attachments and the
//! schema is a hint. The deadline of the job and its cancel token end the run at once: the stream
//! is dropped, which aborts the generation.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::candidates::Candidate;
use super::effort::applied_effort;
use super::errors::{contains_sensitive, sanitize, JobErrorCode};
use super::guard;
use super::job::Step;
use super::model_source::ModelSource;
use super::trace;

mod outcome;
mod request;

use outcome::Miss;
pub(crate) use outcome::{
    Attempt, Blocked, Cause, Failed, FailedKind, JobEnd, JobRun, Outcome, RanStep, Recheck,
    Replace, Start, StepEnd, StepRun,
};
pub(crate) use request::request;
use request::{answer, ask_user};
#[cfg(test)]
pub(super) use request::{start_failure, stream_failure};

/// The fixed sentence haex-vault adds after the input (`contracts/job-format.md` §Auftrag).
const FORMAT_SENTENCE: &str =
    "Answer with valid JSON only, without any other text, matching this JSON schema:";

/// Runs `step`: the model of `start` is asked once; when it gives nothing usable, or `start` says
/// that the default model cannot be asked, `replace` asks the user which other model takes the step,
/// and that model is asked once in turn. No model is ever tried without the user's answer. The time
/// the user takes is added to `deadline`, which the next step then keeps. `handed` is the part of an
/// earlier step's result the step reads (`from`).
pub(crate) async fn run_step(
    source: &dyn ModelSource,
    step: &Step,
    start: &Start,
    replace: &dyn Replace,
    cancel: &CancellationToken,
    deadline: &mut Instant,
    handed: Option<&str>,
) -> StepRun {
    // The scripts of everything the model reads may come back in its answer.
    let context = [
        Some(step.instruction.as_str()),
        step.input.text.as_deref(),
        handed,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n");
    let mut attempts = Vec::new();
    let mut last = (JobErrorCode::Unavailable, "no model was tried".to_owned());
    let mut tried: Vec<String> = Vec::new();
    let mut next: Option<Candidate> = match start {
        Start::Model(candidate) => Some(Candidate::clone(candidate)),
        Start::Ask(blocked) => {
            // Nothing is sent: the model is named in the provenance and the user is asked first.
            tried.push(blocked.id.clone());
            let reason = blocked.reason.clone();
            let kind = match blocked.cause {
                Cause::CannotTake => FailedKind::CannotTake,
                Cause::NotAvailable => FailedKind::NotAvailable,
            };
            if let Some((name, place)) = &blocked.known {
                attempts.push(Attempt {
                    model: name.clone(),
                    place: *place,
                    effort: "none".into(),
                    outcome: Outcome::Unavailable,
                    reason: Some(reason.clone()),
                });
            }
            last = (JobErrorCode::NoCapableModel, reason.clone());
            let failed = Failed {
                model_id: blocked.id.clone(),
                model_name: blocked
                    .known
                    .as_ref()
                    .map(|(name, _)| name.clone())
                    .unwrap_or_default(),
                kind,
                reason: Some(reason),
            };
            let chosen = ask_user(replace, step, &failed, &tried, cancel, deadline).await;
            if cancel.is_cancelled() {
                return StepRun {
                    attempts,
                    end: StepEnd::Cancelled,
                };
            }
            chosen
        }
    };
    while let Some(candidate) = next.take() {
        let candidate = &candidate;
        tried.push(candidate.model.id.clone());
        // The effort is the user's choice for this model, never the extension's wish.
        let applied = applied_effort(candidate.ceiling, candidate.model.capabilities.as_ref());
        let secrets = candidate.model.secrets();
        let known: Vec<&str> = secrets.iter().map(String::as_str).collect();
        let attempt = |outcome, reason: Option<String>| Attempt {
            model: candidate.model.name.clone(),
            place: candidate.model.place,
            effort: applied.reported().to_owned(),
            outcome,
            reason: reason.map(|r| sanitize(&r, &known)),
        };
        let started = AtomicBool::new(false);
        let asked = answer(
            source,
            candidate,
            request(step, candidate, &applied, handed),
            &started,
        );
        // `biased`: a job cancelled or over time before this try must not start a request.
        let outcome = tokio::select! {
            biased;
            () = cancel.cancelled() => {
                if started.load(Ordering::Acquire) {
                    trace::tried(&candidate.model, applied.reported(), Outcome::Cancelled);
                    attempts.push(attempt(Outcome::Cancelled, None));
                }
                return StepRun { attempts, end: StepEnd::Cancelled };
            },
            () = tokio::time::sleep_until(*deadline) => {
                trace::tried(&candidate.model, applied.reported(), Outcome::Timeout);
                attempts.push(attempt(Outcome::Timeout, None));
                return StepRun {
                    attempts,
                    end: StepEnd::Failed(JobErrorCode::Timeout, "the job took too long".into()),
                };
            }
            outcome = asked => outcome,
        };
        let miss = match outcome {
            Ok(text) => match guard::check(&text, &context, &step.format.schema) {
                Ok(value) if contains_sensitive(&value, &known) => {
                    Miss::Unusable("sensitive output".into())
                }
                Ok(value) => {
                    trace::tried(&candidate.model, applied.reported(), Outcome::Used);
                    attempts.push(attempt(Outcome::Used, None));
                    return StepRun {
                        attempts,
                        end: StepEnd::Used(value),
                    };
                }
                Err(unusable) => Miss::Unusable(unusable.reason()),
            },
            Err(miss) => miss,
        };
        let (outcome, kind, code, reason) = match miss {
            Miss::Unusable(reason) => (
                Outcome::Unusable,
                FailedKind::Unusable,
                JobErrorCode::Unusable,
                reason,
            ),
            Miss::Unavailable(reason) => (
                Outcome::Unavailable,
                FailedKind::Unavailable,
                JobErrorCode::Unavailable,
                reason,
            ),
        };
        trace::tried(&candidate.model, applied.reported(), outcome);
        if outcome == Outcome::Unusable {
            trace::failed(&candidate.model, "answer", &reason);
        }
        let entry = attempt(outcome, Some(reason));
        last = (code, entry.reason.clone().unwrap_or_default());
        // The model gave nothing: haex-vault does not try another on its own, the user chooses.
        let failed = Failed {
            model_id: candidate.model.id.clone(),
            model_name: candidate.model.name.clone(),
            kind,
            reason: entry.reason.clone(),
        };
        let chosen = ask_user(replace, step, &failed, &tried, cancel, deadline).await;
        attempts.push(entry);
        if cancel.is_cancelled() {
            return StepRun {
                attempts,
                end: StepEnd::Cancelled,
            };
        }
        next = chosen;
    }
    StepRun {
        attempts,
        end: StepEnd::Failed(last.0, last.1),
    }
}

/// Runs the steps of a job in order. Before every step but the first, `recheck` says whether the
/// step's planned model may still be used; when it may not, the user is asked which other model takes
/// the step (a grant withdrawn while the job ran, `contracts/bridge.md` §Lebenszyklus), and when no
/// other model can, the step ends with `no_capable_model`. A step reads the result of an earlier one
/// through `from`; when the part is missing from that result, the step ends `unusable` without trying
/// a model, since another model cannot change what the earlier step gave. The first step that ends
/// without a result ends the job.
pub(crate) async fn run_job(
    source: &dyn ModelSource,
    steps: &[(Step, Start)],
    recheck: &dyn Recheck,
    replace: &dyn Replace,
    cancel: &CancellationToken,
    deadline: Instant,
) -> JobRun {
    let mut deadline = deadline;
    let mut ran = Vec::new();
    let mut results: Vec<(String, Value)> = Vec::new();
    for (index, (step, planned)) in steps.iter().enumerate() {
        let record = |attempts: Vec<Attempt>| RanStep {
            step_id: step.id.clone(),
            format_name: step.format.name.clone(),
            format_version: step.format.version,
            attempts,
        };
        let fail = |steps: Vec<RanStep>, code, message: &str| JobRun {
            steps,
            end: JobEnd::Failed {
                step_id: step.id.clone(),
                code,
                message: message.into(),
            },
        };
        let start = match planned {
            Start::Model(candidate) if index > 0 => {
                match recheck.still_allowed(std::slice::from_ref(candidate)).await {
                    None => {
                        ran.push(record(Vec::new()));
                        return fail(
                            ran,
                            JobErrorCode::Unavailable,
                            "the grants could not be read",
                        );
                    }
                    Some(left) => match left.into_iter().next() {
                        Some(candidate) => Start::Model(Box::new(candidate)),
                        // The user decides what takes the step now.
                        None => Start::Ask(Blocked {
                            id: candidate.model.id.clone(),
                            known: Some((candidate.model.name.clone(), candidate.model.place)),
                            cause: Cause::NotAvailable,
                            reason: "a grant was withdrawn".into(),
                        }),
                    },
                }
            }
            planned => planned.clone(),
        };
        let handed = match &step.input.from {
            None => None,
            Some(from) => {
                let part = results
                    .iter()
                    .find(|(id, _)| *id == from.step)
                    .and_then(|(_, result)| result.pointer(&from.pointer));
                let Some(part) = part else {
                    ran.push(record(Vec::new()));
                    return fail(ran, JobErrorCode::Unusable, "from missing");
                };
                Some(part.to_string())
            }
        };
        let run = run_step(
            source,
            step,
            &start,
            replace,
            cancel,
            &mut deadline,
            handed.as_deref(),
        )
        .await;
        ran.push(record(run.attempts));
        match run.end {
            StepEnd::Used(value) => results.push((step.id.clone(), value)),
            StepEnd::Failed(code, message) => return fail(ran, code, &message),
            StepEnd::Cancelled => {
                return JobRun {
                    steps: ran,
                    end: JobEnd::Cancelled,
                }
            }
        }
    }
    JobRun {
        steps: ran,
        end: JobEnd::Completed(results),
    }
}
