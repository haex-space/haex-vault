//! The real backend of an extension that delivers suites (spec 111 T046, research R7, A3):
//! the call of `selftest_run` through a frame of the extension, and the raw read and delete of its
//! table of results.
//!
//! The call is the one an agent's tool call makes, without the agent: the app builds the
//! [`ExtensionTool`] from the extension's own definition and the frame is opened the same way. The
//! table belongs to the extension, so every column can hold anything: a value of the wrong kind
//! reads as missing, and a text is read only a little past its limit. Table names compare without
//! regard to case, as SQLite resolves them.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use haex_crdt::rusqlite::types::Value;
use haex_crdt::rusqlite::ToSql;
use serde_json::{json, Value as Json};
use tokio_util::sync::CancellationToken;

use super::extension_discovery::TestExtension;
use super::extension_suite::{
    CallFailure, ExtensionBackend, FailureKind, RawRow, RawRows, MAX_BYTES, MAX_CHECK_ID,
    MAX_DETAIL, MAX_NAME,
};
use crate::chat::tools::{Tool, ToolResult};
use crate::error::HaexError;
use crate::extensions::agent_tools::tool::{ExtensionTool, Links};
use crate::storage::query::Query;
use crate::vault_gate::VaultDb;

pub struct VaultExtensionBackend {
    db: VaultDb,
    links: Arc<dyn Links>,
    extension: TestExtension,
    /// The test files of the run, by name (research A5).
    files: BTreeMap<String, String>,
}

impl VaultExtensionBackend {
    pub fn new(db: VaultDb, links: Arc<dyn Links>, extension: TestExtension) -> Self {
        Self {
            db,
            links,
            extension,
            files: BTreeMap::new(),
        }
    }

    /// The same backend, naming the test files of the run in every call.
    pub fn with_files(self, files: BTreeMap<String, String>) -> Self {
        Self { files, ..self }
    }

    /// The table's name quoted for SQL. The name is built from a verified prefix, so a quote in it
    /// is a bug that must not reach a statement.
    fn table(&self) -> Result<String, String> {
        let table = &self.extension.table;
        if table.contains('"') {
            return Err("the name of the table of results is not valid".to_owned());
        }
        Ok(format!("\"{table}\""))
    }
}

/// How a call ended, from what [`ExtensionTool`] answered. The tool's own error codes tell a frame
/// that did not start from a deadline and from a failure; an error the extension reported itself
/// is a failed call with its text. An answer that says `done: false` is a suite that did not
/// finish; an answer that says nothing usable is accepted, because the results are what counts.
pub fn outcome_of(result: &ToolResult) -> Result<(), CallFailure> {
    let content: Json = serde_json::from_str(&result.content).unwrap_or(Json::Null);
    if result.is_error {
        let text = |key: &str| content.get(key).and_then(Json::as_str).map(str::to_owned);
        let kind = match text("error").as_deref() {
            Some("extension_unavailable" | "tool_unavailable") => FailureKind::NotStarted,
            Some("timeout") => FailureKind::TimedOut,
            _ => FailureKind::Failed,
        };
        let message = text("message")
            .or_else(|| text("data"))
            .unwrap_or_else(|| "the call failed".to_owned());
        return Err(CallFailure { kind, message });
    }
    let answer = content
        .get("data")
        .and_then(Json::as_str)
        .and_then(|data| serde_json::from_str::<Json>(data).ok());
    if answer.and_then(|a| a.get("done").and_then(Json::as_bool)) == Some(false) {
        return Err(CallFailure {
            kind: FailureKind::Failed,
            message: "the extension said the suite was not done".to_owned(),
        });
    }
    Ok(())
}

/// The input of a call of `selftest_run`; `files` only when the run wrote any.
pub fn input(
    run_id: &str,
    suite: &str,
    deadline: Duration,
    files: &BTreeMap<String, String>,
) -> Json {
    let mut input = json!({
        "runId": run_id,
        "suite": suite,
        "deadlineMs": u64::try_from(deadline.as_millis()).unwrap_or(u64::MAX),
    });
    if !files.is_empty() {
        input["files"] = json!(files);
    }
    input
}

/// A text column as [`cut`] selects it.
fn text(value: Value) -> Option<String> {
    match value {
        Value::Blob(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        _ => None,
    }
}

fn int(value: Value) -> Option<i64> {
    match value {
        Value::Integer(number) => Some(number),
        _ => None,
    }
}

fn real(value: Value) -> Option<f64> {
    match value {
        Value::Real(number) => Some(number),
        Value::Integer(number) => Some(number as f64),
        _ => None,
    }
}

/// The first `bytes` bytes of a text column, any other kind as missing. As bytes, because SQLite's
/// `substr` of a text stops at an embedded NUL.
fn cut(column: &str, bytes: usize) -> String {
    format!(
        "CASE WHEN typeof({column}) = 'text' THEN substr(CAST({column} AS BLOB), 1, {bytes}) END"
    )
}

/// The bytes that hold more than `chars` characters, so a text over its limit still shows.
const fn over_chars(chars: usize) -> usize {
    4 * chars + 1
}

fn db_error(error: HaexError) -> String {
    error.to_string()
}

#[async_trait]
impl ExtensionBackend for VaultExtensionBackend {
    async fn call(&self, run_id: &str, suite: &str, deadline: Duration) -> Result<(), CallFailure> {
        let tool = ExtensionTool::with_timeout(
            self.extension.def.clone(),
            Arc::clone(&self.links),
            deadline,
        );
        let input = input(run_id, suite, deadline, &self.files);
        outcome_of(&tool.execute(input, CancellationToken::new()).await)
    }

    async fn read_rows(&self, run_id: &str, limit: usize) -> Result<RawRows, String> {
        let quoted = self.table()?;
        let name = self.extension.table.clone();
        let run_id = run_id.to_owned();
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.db
            .read(move |q| {
                // An extension whose frame never started has not created its table yet.
                let exists = q
                    .query_row(
                        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1 COLLATE NOCASE",
                        &[&name],
                        |r| r.get::<_, i64>(0),
                    )?
                    .is_some();
                if !exists {
                    return Ok(RawRows::default());
                }
                let select = format!(
                    "SELECT seq, {}, {}, {}, {}, duration_ms, {}, value, {}, target \
                     FROM {quoted} WHERE run_id = ?1 ORDER BY seq LIMIT ?2",
                    // Longer than any suite id or outcome, so a cut one matches none.
                    cut("suite", over_chars(MAX_NAME)),
                    cut("check_id", over_chars(MAX_CHECK_ID)),
                    cut("name", over_chars(MAX_NAME)),
                    cut("outcome", over_chars(MAX_NAME)),
                    cut("detail", MAX_DETAIL + 1),
                    // A unit counts only against the text budget of all rows.
                    cut("unit", MAX_BYTES + 1),
                );
                let params: [&dyn ToSql; 2] = [&run_id, &limit];
                let rows = q.query_map(&select, &params, |r| {
                    Ok(RawRow {
                        seq: int(r.get(0)?),
                        suite: text(r.get(1)?),
                        check_id: text(r.get(2)?),
                        name: text(r.get(3)?),
                        outcome: text(r.get(4)?),
                        duration_ms: int(r.get(5)?),
                        detail: text(r.get(6)?),
                        value: real(r.get(7)?),
                        unit: text(r.get(8)?),
                        target: real(r.get(9)?),
                    })
                })?;
                let total = q
                    .query_row(
                        &format!("SELECT count(*) FROM {quoted} WHERE run_id = ?1"),
                        &[&run_id],
                        |r| r.get::<_, i64>(0),
                    )?
                    .unwrap_or(0);
                let omitted = u64::try_from(total)
                    .unwrap_or(0)
                    .saturating_sub(rows.len() as u64);
                Ok(RawRows { rows, omitted })
            })
            .await
            .map_err(db_error)
    }

    async fn delete_rows(&self, run_id: &str) -> Result<(), String> {
        let quoted = self.table()?;
        let name = self.extension.table.clone();
        let run_id = run_id.to_owned();
        self.db
            .write(move |tx| {
                let exists = tx
                    .query_row(
                        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1 COLLATE NOCASE",
                        &[&name],
                        |r| r.get::<_, i64>(0),
                    )?
                    .is_some();
                if exists {
                    tx.execute(
                        &format!("DELETE FROM {quoted} WHERE run_id = ?1"),
                        &[&run_id],
                    )?;
                }
                Ok(())
            })
            .await
            .map_err(db_error)
    }
}
