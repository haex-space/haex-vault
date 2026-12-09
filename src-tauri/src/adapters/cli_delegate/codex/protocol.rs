//! The JSON-RPC messages of the Codex app-server: building and writing requests and reading what the server sends back.

use serde_json::{json, Value};
use std::io;
use tokio::io::{AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};

pub(in super::super) fn build_request(id: i64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

pub(in super::super) async fn write_message(
    stdin: &mut ChildStdin,
    value: &Value,
) -> io::Result<()> {
    let mut line = serde_json::to_vec(value)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    line.push(b'\n');
    stdin.write_all(&line).await
}

#[derive(Debug, PartialEq)]
pub(in super::super) enum Line {
    Response {
        id: i64,
        value: Value,
    },
    ServerRequest {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
    Unrecognized,
    Eof,
}

pub(in super::super) fn categorize_line(line: Option<&str>) -> Line {
    let Some(line) = line else {
        return Line::Eof;
    };
    if line.trim().is_empty() {
        return Line::Unrecognized;
    }
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Line::Unrecognized;
    };
    let method = value
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_string);
    match (value.get("id"), method) {
        (Some(id), Some(method)) => Line::ServerRequest {
            id: id.clone(),
            method,
            params: value.get("params").cloned().unwrap_or(Value::Null),
        },
        (None, Some(method)) => Line::Notification {
            method,
            params: value.get("params").cloned().unwrap_or(Value::Null),
        },
        (Some(id), None) => match id.as_i64() {
            Some(id) => Line::Response { id, value },
            None => Line::Unrecognized,
        },
        (None, None) => Line::Unrecognized,
    }
}

/// `turn/completed` fires for both a successful **and a failed** turn —
/// there is no separate `turn/failed` notification on the actual wire for
/// this case, only `turn.status` inside `turn/completed` distinguishes them
/// (confirmed live: an authentication failure produces `turn/completed` with
/// `status: "failed"` and a populated `turn.error`, research.md §6). Returns
/// the failure message, or `None` for a normal completion.
pub(in super::super) fn turn_completed_failure(params: &Value) -> Option<String> {
    let turn = params.get("turn")?;
    if turn.get("status").and_then(Value::as_str) != Some("failed") {
        return None;
    }
    Some(
        turn.get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("codex turn failed")
            .to_string(),
    )
}

pub(in super::super) async fn read_line(
    lines: &mut Lines<BufReader<ChildStdout>>,
) -> io::Result<Line> {
    Ok(categorize_line(lines.next_line().await?.as_deref()))
}
