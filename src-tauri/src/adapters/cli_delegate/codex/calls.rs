//! Request/response calls to the app-server with their timeouts, and the bounded reading of its output.

use super::super::autonomy::AutonomyMode;
use super::super::web_block;
use super::super::{DelegateChatContext, DelegateVendor};
use super::{
    build_request, haex_startup_of, read_line, respond_to_server_request, write_message,
    HaexStartup, Line, HANDSHAKE_TIMEOUT, MAX_STDERR_BYTES,
};
use crate::adapters::AdapterError;
use serde_json::Value;
use std::path::Path;
use tokio::io::{AsyncRead, AsyncReadExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};

#[allow(clippy::too_many_arguments)]
pub(super) async fn call(
    stdin: &mut ChildStdin,
    lines: &mut Lines<BufReader<ChildStdout>>,
    next_id: &mut i64,
    startup: &mut HaexStartup,
    method: &str,
    params: Value,
    context: &DelegateChatContext,
    thread_id: Option<uuid::Uuid>,
    autonomy_mode: AutonomyMode,
    workspace_root: &Path,
) -> Result<Value, AdapterError> {
    let id = *next_id;
    *next_id += 1;
    write_message(stdin, &build_request(id, method, params))
        .await
        .map_err(|error| AdapterError::Http {
            reason: format!("failed to write {method} request: {error}"),
        })?;
    loop {
        match read_line(lines).await.map_err(|error| AdapterError::Http {
            reason: format!("failed to read app-server response to {method}: {error}"),
        })? {
            Line::Response {
                id: response_id,
                value,
            } if response_id == id => {
                if let Some(error) = value.get("error") {
                    let reason = format!("codex {method} failed: {error}");
                    if matches!(method, "config/read" | "experimentalFeature/list") {
                        return Err(AdapterError::Unavailable {
                            reason: web_block::refusal(DelegateVendor::Codex, &reason),
                        });
                    }
                    return Err(AdapterError::Http { reason });
                }
                return Ok(value.get("result").cloned().unwrap_or(Value::Null));
            }
            Line::ServerRequest { id, method, params } => {
                respond_to_server_request(
                    stdin,
                    id,
                    &method,
                    params,
                    context,
                    thread_id,
                    autonomy_mode,
                    workspace_root,
                )
                .await
                .map_err(|error| AdapterError::Http {
                    reason: format!("failed to answer Codex approval request: {error}"),
                })?;
            }
            Line::Notification { method, params } => {
                if let Some(state) = haex_startup_of(&method, &params) {
                    *startup = state;
                }
            }
            Line::Eof => {
                return Err(AdapterError::Http {
                    reason: format!("codex app-server exited before responding to {method}"),
                });
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn call_with_timeout(
    stdin: &mut ChildStdin,
    lines: &mut Lines<BufReader<ChildStdout>>,
    next_id: &mut i64,
    startup: &mut HaexStartup,
    method: &str,
    params: Value,
    context: &DelegateChatContext,
    thread_id: Option<uuid::Uuid>,
    autonomy_mode: AutonomyMode,
    workspace_root: &Path,
) -> Result<Value, AdapterError> {
    tokio::time::timeout(
        HANDSHAKE_TIMEOUT,
        call(
            stdin,
            lines,
            next_id,
            startup,
            method,
            params,
            context,
            thread_id,
            autonomy_mode,
            workspace_root,
        ),
    )
    .await
    .map_err(|_| AdapterError::Http {
        reason: format!("codex {method} handshake timed out after {HANDSHAKE_TIMEOUT:?}"),
    })?
}

pub(in super::super) async fn read_limited<R: AsyncRead + Unpin>(mut reader: R) -> Vec<u8> {
    let mut output = Vec::new();
    let mut buffer = [0_u8; 4096];
    while let Ok(read) = reader.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        let remaining = MAX_STDERR_BYTES.saturating_sub(output.len());
        if remaining > 0 {
            output.extend_from_slice(&buffer[..read.min(remaining)]);
        }
    }
    output
}

/// `error` of a failed start with the program's stderr added to a generic reason, so a switch the
/// program refused (`Error: Unknown feature flag: …`) reaches the person (spec 102 FR-007). A
/// typed reason (`Unavailable`, refused credentials) stays as it is.
pub(in super::super) fn with_stderr(error: AdapterError, stderr: &str) -> AdapterError {
    let stderr = stderr.trim();
    match error {
        AdapterError::Http { reason } if !stderr.is_empty() => AdapterError::Http {
            reason: format!("{reason}: {stderr}"),
        },
        other => other,
    }
}
