//! Tests for the run of the checks (spec 113 FR-001 to FR-003, FR-019): the scripted adapter of the
//! evaluation answers, a silent one never does, a failing one errors; the rows land in a vector.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::{end_line, log_line, run_checks, Limits, RowSink, RunContext, RunEnd};
use crate::adapters::types::{
    AdapterStream, ChatRequest, Sampling, StreamChunk, ToolTemplateProbe,
};
use crate::adapters::{AdapterError, ProviderAdapter, ProviderModel};
use crate::chat::eval::testing::{calls, Scripted};
use crate::chat::model_checks::requests::{tool, TOOL_NAME};
use crate::chat::model_checks::store::{Check, CheckRow, FailureKind, Status, Versions};

const VERSIONS: Versions = Versions {
    suite: 1,
    support: 1,
};
const ROOMY: Limits = Limits {
    budget: Duration::from_secs(30),
    min_start: Duration::ZERO,
    check_deadline: Duration::from_secs(25),
};

fn ctx() -> RunContext<'static> {
    RunContext {
        model_id: "m",
        file_sha256: "aaa",
        versions: VERSIONS,
        format: Some("hermes-json"),
    }
}

#[derive(Default)]
struct Rows(Mutex<Vec<CheckRow>>);

#[async_trait]
impl RowSink for Rows {
    async fn put(&self, row: CheckRow) {
        self.0.lock().unwrap().push(row);
    }
}

impl Rows {
    fn all(&self) -> Vec<CheckRow> {
        self.0.lock().unwrap().clone()
    }
}

/// A model whose stream never delivers anything: a request that takes longer than any budget.
struct Silent;

#[async_trait]
impl ProviderAdapter for Silent {
    async fn list_models(&self) -> Result<Vec<ProviderModel>, AdapterError> {
        Ok(Vec::new())
    }

    async fn stream_chat(&self, _req: ChatRequest) -> Result<AdapterStream, AdapterError> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let _keep_open = tx;
            std::future::pending::<()>().await;
        });
        Ok(AdapterStream::new(rx, task.abort_handle()))
    }
}

/// A model the engine cannot start a request on.
struct Failing;

#[async_trait]
impl ProviderAdapter for Failing {
    async fn list_models(&self) -> Result<Vec<ProviderModel>, AdapterError> {
        Ok(Vec::new())
    }

    async fn stream_chat(&self, _req: ChatRequest) -> Result<AdapterStream, AdapterError> {
        Err(AdapterError::Unavailable {
            reason: "SECRET-ENGINE-DETAIL".to_owned(),
        })
    }
}

fn weather_call() -> Scripted {
    Scripted::new(|_| vec![calls(vec![(TOOL_NAME, json!({"city": "Paris"}))])])
}

#[tokio::test]
async fn a_missing_check_runs_with_the_fixed_request_and_its_row_is_written() {
    let model = weather_call();
    let rows = Rows::default();

    let end = run_checks(
        &model,
        &ctx(),
        &[Check::ToolCall],
        &rows,
        &CancellationToken::new(),
        ROOMY,
    )
    .await;

    assert_eq!(end, RunEnd::Finished);
    let written = rows.all();
    assert_eq!(written.len(), 1);
    let row = &written[0];
    assert_eq!(
        (
            row.check,
            row.status,
            row.failure_kind,
            row.matched_marker.as_deref()
        ),
        (Check::ToolCall, Status::Passed, None, None)
    );
    assert_eq!(
        (row.model_id.as_str(), row.file_sha256.as_str()),
        ("m", "aaa")
    );
    assert_eq!(row.versions, VERSIONS);

    let seen = model.seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "one request");
    let request = &seen[0];
    assert_eq!(request.sampling, Sampling::Deterministic, "FR-002");
    assert!(!request.reasoning_requested);
    assert_eq!(request.tools, vec![tool()]);
    assert!(
        request.max_new_tokens.is_some_and(|cap| cap > 0),
        "a bounded answer"
    );
    assert!(request.system_prompt.is_none() && request.thread_id.is_none());
}

#[tokio::test]
async fn a_leaked_call_is_a_failed_row_that_names_the_marker_and_never_the_answer() {
    let model = Scripted::new(|_| {
        vec![StreamChunk::Delta {
            content: "<tool_call>{'name': 'get_weather'} SECRET-ANSWER-TEXT".to_owned(),
            reasoning: None,
        }]
    });
    let rows = Rows::default();

    run_checks(
        &model,
        &ctx(),
        &[Check::ToolCall],
        &rows,
        &CancellationToken::new(),
        ROOMY,
    )
    .await;

    let row = rows.all().remove(0);
    assert_eq!(row.status, Status::Failed);
    assert_eq!(row.failure_kind, Some(FailureKind::LeakedToolCall));
    assert_eq!(row.matched_marker.as_deref(), Some("<tool_call>"));
    let line = log_line(&ctx(), &row);
    assert!(line.contains("marker=<tool_call>") && line.contains("kind=leaked_tool_call"));
    assert!(line.contains("format=hermes-json") && line.contains("check=tool_call"));
    assert!(!line.contains("SECRET-ANSWER-TEXT"), "SC-006: {line}");
    assert!(!format!("{row:?}").contains("SECRET-ANSWER-TEXT"));
}

#[tokio::test]
async fn a_template_that_ignores_tools_skips_the_tool_check_without_asking() {
    let mut model = weather_call();
    model.probe = ToolTemplateProbe::IgnoresTools;
    let rows = Rows::default();

    let end = run_checks(
        &model,
        &ctx(),
        &[Check::ToolCall],
        &rows,
        &CancellationToken::new(),
        ROOMY,
    )
    .await;

    assert_eq!(end, RunEnd::Finished);
    let written = rows.all();
    assert_eq!(written[0].status, Status::Skipped);
    assert_eq!(written[0].duration_ms, 0);
    assert!(model.seen.lock().unwrap().is_empty(), "no request was made");
}

#[tokio::test]
async fn an_engine_error_is_an_error_row_without_the_error_text_and_the_run_finishes() {
    let rows = Rows::default();

    let end = run_checks(
        &Failing,
        &ctx(),
        &[Check::ToolCall],
        &rows,
        &CancellationToken::new(),
        ROOMY,
    )
    .await;

    assert_eq!(end, RunEnd::Finished, "an error is a finished check");
    let row = rows.all().remove(0);
    assert_eq!((row.status, row.failure_kind), (Status::Error, None));
    assert!(!format!("{row:?} {}", log_line(&ctx(), &row)).contains("SECRET-ENGINE-DETAIL"));
}

#[tokio::test]
async fn skip_ends_the_run_at_once_and_the_check_in_flight_has_no_row() {
    let rows = Rows::default();
    let skip = CancellationToken::new();
    let later = skip.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        later.cancel();
    });

    let started = Instant::now();
    let end = run_checks(&Silent, &ctx(), &[Check::ToolCall], &rows, &skip, ROOMY).await;

    assert_eq!(end, RunEnd::Skipped);
    assert!(rows.all().is_empty());
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_run_that_was_skipped_before_it_began_asks_nothing() {
    let model = weather_call();
    let skip = CancellationToken::new();
    skip.cancel();

    let end = run_checks(
        &model,
        &ctx(),
        &[Check::ToolCall],
        &Rows::default(),
        &skip,
        ROOMY,
    )
    .await;

    assert_eq!(end, RunEnd::Skipped);
    assert!(model.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_request_that_outlasts_the_budget_is_not_finished_and_not_failed() {
    let rows = Rows::default();
    let limits = Limits {
        budget: Duration::from_millis(100),
        min_start: Duration::ZERO,
        check_deadline: Duration::from_secs(10),
    };

    let end = run_checks(
        &Silent,
        &ctx(),
        &[Check::ToolCall],
        &rows,
        &CancellationToken::new(),
        limits,
    )
    .await;

    assert_eq!(end, RunEnd::Budget);
    assert!(
        rows.all().is_empty(),
        "no row, so no verdict against the model"
    );
}

#[tokio::test]
async fn a_request_that_outlasts_its_own_deadline_is_a_finished_error_not_a_failure() {
    let rows = Rows::default();
    let limits = Limits {
        budget: Duration::from_secs(30),
        min_start: Duration::ZERO,
        check_deadline: Duration::from_millis(100),
    };

    let end = run_checks(
        &Silent,
        &ctx(),
        &[Check::ToolCall],
        &rows,
        &CancellationToken::new(),
        limits,
    )
    .await;

    assert_eq!(end, RunEnd::Finished, "the check has a result");
    let row = rows.all().remove(0);
    assert_eq!((row.status, row.failure_kind), (Status::Error, None));
    assert!(row.duration_ms >= 100, "it waited for its deadline");
}

#[tokio::test]
async fn a_check_is_not_started_with_less_time_left_than_it_needs() {
    let model = weather_call();
    let limits = Limits {
        budget: Duration::from_secs(3),
        min_start: Duration::from_secs(4),
        check_deadline: Duration::from_secs(2),
    };

    let end = run_checks(
        &model,
        &ctx(),
        &[Check::ToolCall],
        &Rows::default(),
        &CancellationToken::new(),
        limits,
    )
    .await;

    assert_eq!(end, RunEnd::Budget);
    assert!(model.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn dropping_the_run_as_a_closing_vault_does_writes_nothing_for_the_check_in_flight() {
    let rows = Rows::default();
    let skip = CancellationToken::new();

    let outcome = tokio::time::timeout(
        Duration::from_millis(100),
        run_checks(&Silent, &ctx(), &[Check::ToolCall], &rows, &skip, ROOMY),
    )
    .await;

    assert!(outcome.is_err(), "the run was dropped, not finished");
    assert!(rows.all().is_empty());
}

#[tokio::test]
async fn a_check_this_build_does_not_ask_is_left_out() {
    let model = weather_call();
    let rows = Rows::default();

    let end = run_checks(
        &model,
        &ctx(),
        &[Check::ThinkingOn],
        &rows,
        &CancellationToken::new(),
        ROOMY,
    )
    .await;

    assert_eq!(end, RunEnd::Finished);
    assert!(rows.all().is_empty() && model.seen.lock().unwrap().is_empty());
}

#[test]
fn an_early_end_has_a_log_line_and_a_finished_run_has_none() {
    assert_eq!(end_line("m", RunEnd::Finished, 1, 0), None);
    assert_eq!(
        end_line("m", RunEnd::Skipped, 0, 1).as_deref(),
        Some("model-check model=m ended=skipped finished=0 missing=1")
    );
    assert_eq!(
        end_line("m", RunEnd::Budget, 2, 3).as_deref(),
        Some("model-check model=m ended=budget finished=2 missing=3")
    );
}
