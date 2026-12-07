//! A model job through the bridge (spec 055 T021, T028, T045): a granted model answers and
//! the extension hears the result with its provenance; without a grant or a consent the user is
//! asked and no model is called; no answer or event carries a key or an address.

use serde_json::{json, Value};
use std::sync::Arc;
use uuid::Uuid;

use super::dispatch::call;
use super::dispatch::tests::{setup, Setup};
use super::events::FRAME_EVENT;
use super::permissions::PERMISSION_REQUEST;
use crate::adapters::AttachmentKind;
use crate::extensions::error::BridgeError;
use crate::model_capabilities::{ModelCapabilities, ReasoningControl, ReasoningOption};
use crate::model_jobs::bridge::COMPLETED_EVENT;
use crate::model_jobs::replacement::{ModelReplacementAnswer, REPLACEMENT_EVENT};
use crate::model_jobs::test_support::{
    model_row, provider, remember, store_models, FakeSource, Script,
};
use crate::model_jobs::JobOwner;
use crate::storage::models::ModelRow;
use crate::storage::providers::{Provider, ProviderKind};

#[path = "model_jobs_run_consent_tests.rs"]
mod consent;
#[path = "model_jobs_run_default_model_tests.rs"]
mod default_model;
#[path = "model_jobs_run_providers_tests.rs"]
mod providers;
#[path = "model_jobs_run_secrets_and_limits_tests.rs"]
mod secrets_and_limits;

pub(super) const GOOD: &str = r#"{"texts":["Das ist ein Test."]}"#;
const KEY: &str = "sk-school-0123456789abcdef";
const PROVIDER_BODY: &str = "student answer body";

pub(super) fn step() -> Value {
    json!({
        "id": "fix",
        "needs": ["text"],
        "instruction": "Korrigiere nur Rechtschreibung.",
        "input": { "text": "Das ist ein Tsest." },
        "format": { "name": "text-fix", "version": 1, "schema": {
            "type": "object",
            "properties": { "texts": { "type": "array", "items": { "type": "string" } } }
        }}
    })
}

pub(super) fn image_step() -> Value {
    let mut read = step();
    read["needs"] = json!(["text", "image"]);
    read["input"]["images"] = json!([{ "mimeType": "image/png", "data": "iVBORw0KGgo=" }]);
    read
}

pub(super) fn job(steps: Vec<Value>) -> Value {
    json!({ "job": { "steps": steps } })
}

/// Stores a provider at `address` with one model per name, and returns the model rows.
pub(super) fn models(
    s: &Setup,
    address: &str,
    names: &[&str],
    images: bool,
) -> (Provider, Vec<ModelRow>) {
    let server = provider(ProviderKind::ApiKey, Some(address), Some(KEY));
    let capabilities = Some(ModelCapabilities {
        accepted_attachment_kinds: Some(if images {
            vec![AttachmentKind::Image]
        } else {
            vec![]
        }),
        ..Default::default()
    });
    let rows: Vec<ModelRow> = names
        .iter()
        .map(|name| model_row(&server, name, capabilities.clone()))
        .collect();
    store_models(&s.ctx.db, &server, &rows);
    (server, rows)
}

pub(super) fn allow(s: &Setup, kind: &str, action: &str, target: &str, status: &str) {
    remember(
        &s.ctx.db,
        s.ctx.session.extension_id,
        (kind, action, target),
        status,
        1,
    );
}

pub(super) fn scripted(s: &Setup, scripts: &[(&str, Script)]) -> Arc<FakeSource> {
    let source = FakeSource::with(scripts);
    s.ctx.host.set_model_source(source.clone());
    source
}

pub(super) fn start(s: &Setup, params: &Value) -> Result<Value, BridgeError> {
    call(&s.ctx, "extension_model_job_start", params)
}

pub(super) fn prompt_of(outcome: Result<Value, BridgeError>) -> Value {
    let error = outcome.expect_err("the user is asked");
    assert_eq!(error.code.as_u16(), 1004, "{error:?}");
    error.details.unwrap()
}

pub(super) fn refused(outcome: Result<Value, BridgeError>) -> (u16, Value) {
    let error = outcome.expect_err("refused");
    (
        error.code.as_u16(),
        error.details.unwrap()["reason"].clone(),
    )
}

/// Waits for the completion event of the job without polling wall-clock time.
pub(super) fn completion(s: &Setup) -> Value {
    s.recorded
        .wait_for(|(name, payload)| name == FRAME_EVENT && payload["type"] == COMPLETED_EVENT)
        ["data"]
        .clone()
}

/// Waits for the question which model takes the step whose model failed, and answers it with
/// `model_id` at `effort`; `None` declines. Returns the question.
pub(super) fn answer_replacement(s: &Setup, choice: Option<(&str, &str, bool)>) -> Value {
    let request = s.recorded.wait_for(|(name, _)| name == REPLACEMENT_EVENT);
    let answered = s.ctx.host.replacements.answer(
        request["requestId"].as_str().unwrap(),
        choice.map(|(model_id, effort, make_default)| ModelReplacementAnswer {
            model_id: model_id.to_owned(),
            effort: effort.to_owned(),
            make_default,
        }),
    );
    assert!(answered, "the question was still open");
    request
}

fn default_model(s: &Setup) -> Option<String> {
    let extension = s.ctx.session.extension_id;
    s.ctx
        .db
        .read_blocking(move |q| {
            crate::extensions::permissions::default_model::get(q, extension).map_err(Into::into)
        })
        .unwrap()
}

fn job_id(answer: &Value) -> Uuid {
    answer["jobId"].as_str().unwrap().parse().unwrap()
}
