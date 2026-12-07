//! The vocabulary of a run: how a try, a step and a job ended, which model is asked first or why none is, and the questions the runner asks its caller.

use super::super::candidates::Candidate;
use super::super::errors::JobErrorCode;
use super::super::job::Step;
use super::super::place::Place;
use async_trait::async_trait;
use serde::Serialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

/// How one try of a model ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Outcome {
    Used,
    Unusable,
    Unavailable,
    Timeout,
    Cancelled,
}

/// One try of a model, as the provenance lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Attempt {
    pub model: String,
    pub place: Place,
    /// The effort actually sent: `none`, `managed`, `low`, `medium`, `high`, `xhigh` or `max`.
    pub effort: String,
    pub outcome: Outcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The model a step goes to first, or why none is asked: the user is then asked before any request
/// is sent (`Replace`).
#[derive(Debug, Clone)]
pub(crate) enum Start {
    Model(Box<Candidate>),
    /// The extension's default model is not asked: it cannot take the step or is not available.
    Ask(Blocked),
}

/// A default model that a step does not go to, as haex-vault knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Blocked {
    pub id: String,
    /// The name and the place, while the vault still has the model.
    pub known: Option<(String, Place)>,
    pub cause: Cause,
    /// Why, for the provenance and the question ("it cannot take images").
    pub reason: String,
}

/// Why a model is not asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cause {
    /// The model cannot do what the step needs (it takes no images).
    CannotTake,
    /// The extension may not use the model (any more), or the vault does not have it.
    NotAvailable,
}

/// The model that gave nothing, and why: what the question to the user names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failed {
    pub model_id: String,
    /// Empty when the vault does not know the model any more.
    pub model_name: String,
    pub kind: FailedKind,
    pub reason: Option<String>,
}

/// How the model failed. The first two happen while the job runs, the others before a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FailedKind {
    Unusable,
    Unavailable,
    CannotTake,
    NotAvailable,
}

impl FailedKind {
    /// As the question to the window spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unusable => "unusable",
            Self::Unavailable => "unavailable",
            Self::CannotTake => "cannot_take",
            Self::NotAvailable => "not_available",
        }
    }
}

/// How a step ended.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StepEnd {
    /// The output, checked against the format.
    Used(Value),
    /// No candidate gave a usable output; the code and message of the last reason.
    Failed(JobErrorCode, String),
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StepRun {
    pub attempts: Vec<Attempt>,
    pub end: StepEnd,
}

/// One step of a job as it ran, for the provenance.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RanStep {
    pub step_id: String,
    pub format_name: String,
    pub format_version: u32,
    pub attempts: Vec<Attempt>,
}

/// How a job ended.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum JobEnd {
    /// Every step's result, in the order of the steps.
    Completed(Vec<(String, Value)>),
    Failed {
        step_id: String,
        code: JobErrorCode,
        message: String,
    },
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct JobRun {
    pub steps: Vec<RanStep>,
    pub end: JobEnd,
}

/// Asked before every step but the first: which of the step's planned candidates the extension
/// may still use. A grant or consent the user withdrew while the job ran holds from the next step
/// on (`contracts/bridge.md` §Lebenszyklus).
#[async_trait]
pub(crate) trait Recheck: Send + Sync {
    /// `None` when the grants could not be read.
    async fn still_allowed(&self, planned: &[Candidate]) -> Option<Vec<Candidate>>;
}

/// Asked when the model of a step gave nothing usable or could not be asked: which other model
/// takes the step. The wait for the user does not count against the job's time.
#[async_trait]
pub(crate) trait Replace: Send + Sync {
    /// The model the user chose, with the effort it may use; `None` when the user declines, no
    /// window answers, no other model can do the step or the job was cancelled. `tried` are the ids
    /// of the models already named for this step, `failed` included.
    async fn replacement(
        &self,
        step: &Step,
        failed: &Failed,
        tried: &[String],
        cancel: &CancellationToken,
    ) -> Option<Candidate>;
}

/// Why one try gave nothing.
pub(super) enum Miss {
    Unusable(String),
    Unavailable(String),
}
