//! Tests for the run of one step (spec 055 T026, T038, T042, T044, change of 2026-11-14): the request,
//! the guard and the format per try, the question to the user instead of a silent second model
//! (while the job runs and before the first request), the deadline and the cancel token.

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::candidates::Candidate;
use super::effort::Level;
use super::job::{self, Step};
use super::model_source::{JobModel, ModelSource, Providers};
use super::runner::{run_step, Blocked, Cause, FailedKind, Outcome, Start, StepEnd, StepRun};
use super::test_support::{model_row, provider, FakeSource, Script, ScriptedReplace};
use crate::adapters::AttachmentKind;
use crate::model_capabilities::{ModelCapabilities, ReasoningControl, ReasoningOption};
use crate::storage::providers::ProviderKind;

#[path = "runner_asking_the_user_tests.rs"]
mod asking_the_user;
#[path = "runner_request_and_failures_tests.rs"]
mod request_and_failures;
#[path = "runner_waiting_for_the_user_tests.rs"]
mod waiting_for_the_user;

const KEY: &str = "sk-school-0123456789abcdef";
const ADDRESS: &str = "http://10.0.0.5:8080/v1";

fn step(extra: Value) -> Step {
    let mut one = json!({
        "id": "fix",
        "needs": ["text"],
        "instruction": "Korrigiere nur Rechtschreibung.",
        "input": { "text": "Das ist ein Tsest." },
        "format": { "name": "text-fix", "version": 1, "schema": {
            "type": "object",
            "required": ["texts"],
            "properties": { "texts": { "type": "array", "items": { "type": "string" } } }
        }}
    });
    if let (Some(one), Some(extra)) = (one.as_object_mut(), extra.as_object()) {
        one.extend(extra.clone());
    }
    job::parse(&json!({ "steps": [one] }))
        .unwrap()
        .steps
        .remove(0)
}

fn candidate(name: &str, ceiling: Level, capabilities: Option<ModelCapabilities>) -> Candidate {
    let server = provider(ProviderKind::ApiKey, Some(ADDRESS), Some(KEY));
    Candidate {
        model: JobModel::new(model_row(&server, name, capabilities), server),
        ceiling,
    }
}

/// The step goes to `first`; the user declines every question.
async fn run(source: &dyn ModelSource, step: &Step, first: &Candidate) -> StepRun {
    let mut deadline = Instant::now() + Duration::from_secs(60);
    run_step(
        source,
        step,
        &Start::Model(Box::new(first.clone())),
        &ScriptedReplace::default(),
        &CancellationToken::new(),
        &mut deadline,
        None,
    )
    .await
}

/// The step goes to the first of `models`; after every failure the user picks the next one, so
/// each model is asked once and only because the user said so.
async fn run_choosing(
    source: &dyn ModelSource,
    step: &Step,
    models: &[Candidate],
) -> (StepRun, ScriptedReplace) {
    let replace = ScriptedReplace::answering(models[1..].iter().cloned().map(Some).collect());
    let mut deadline = Instant::now() + Duration::from_secs(60);
    let run = run_step(
        source,
        step,
        &Start::Model(Box::new(models[0].clone())),
        &replace,
        &CancellationToken::new(),
        &mut deadline,
        None,
    )
    .await;
    (run, replace)
}

fn outcomes(run: &StepRun) -> Vec<(String, Outcome, Option<String>)> {
    run.attempts
        .iter()
        .map(|a| (a.model.clone(), a.outcome, a.reason.clone()))
        .collect()
}

const GOOD: &str = r#"{"texts":["Das ist ein Test."]}"#;

/// The default model `model` that a step cannot go to.
fn blocked(model: &Candidate, cause: Cause) -> Blocked {
    Blocked {
        id: model.model.id.clone(),
        known: Some((model.model.name.clone(), model.model.place)),
        cause,
        reason: match cause {
            Cause::CannotTake => "it cannot take images".into(),
            Cause::NotAvailable => "the model is not available to the extension".into(),
        },
    }
}

/// A question that takes five minutes of the user's time.
struct SlowAnswer(Candidate);

#[async_trait::async_trait]
impl super::runner::Replace for SlowAnswer {
    async fn replacement(
        &self,
        _step: &Step,
        _failed: &super::runner::Failed,
        _tried: &[String],
        _cancel: &CancellationToken,
    ) -> Option<Candidate> {
        tokio::time::sleep(Duration::from_secs(300)).await;
        Some(self.0.clone())
    }
}

/// A question the job is cancelled during, whatever the user would have answered.
struct CancelWhileAsking(Candidate);

#[async_trait::async_trait]
impl super::runner::Replace for CancelWhileAsking {
    async fn replacement(
        &self,
        _step: &Step,
        _failed: &super::runner::Failed,
        _tried: &[String],
        cancel: &CancellationToken,
    ) -> Option<Candidate> {
        cancel.cancel();
        Some(self.0.clone())
    }
}
