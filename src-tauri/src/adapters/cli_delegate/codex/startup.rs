//! Holds a turn back until HaexVault's own MCP server has started, and reads what the program says about it.

use super::super::autonomy::AutonomyMode;
use super::super::haex_mcp;
use super::super::DelegateChatContext;
use super::{read_line, respond_to_server_request, Line};
use crate::adapters::AdapterError;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use tokio::io::{BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};

/// How long a turn waits for HaexVault's own MCP server to finish starting. Codex starts its MCP
/// servers in the background, and a turn that begins before one is ready has no tools of it for
/// the whole turn: the model then answers that the tools are not available.
pub(super) const HAEX_STARTUP_TIMEOUT: Duration = Duration::from_secs(15);

/// What the program has said about the start of HaexVault's MCP server so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in super::super) enum HaexStartup {
    /// Nothing yet: it is starting, or this version of the program does not report it.
    #[default]
    Pending,
    Ready,
    /// It did not start (or was cancelled); the program will answer without its tools.
    Failed,
}

/// The start state a notification names for HaexVault's server, or none when it is about another
/// server or says only that the start is under way. Pure and unit-testable.
pub(in super::super) fn haex_startup_of(method: &str, params: &Value) -> Option<HaexStartup> {
    if method != "mcpServer/startupStatus/updated" {
        return None;
    }
    if params.get("name").and_then(Value::as_str) != Some(haex_mcp::SERVER_NAME) {
        return None;
    }
    match params.get("status").and_then(Value::as_str)? {
        "ready" => Some(HaexStartup::Ready),
        "failed" | "cancelled" => Some(HaexStartup::Failed),
        _ => None,
    }
}

/// Holds the turn back until HaexVault's MCP server has started (or failed to, or the time is up),
/// answering what the program asks meanwhile. A program that reports nothing is waited for only
/// up to [`HAEX_STARTUP_TIMEOUT`], then the turn starts as before.
#[allow(clippy::too_many_arguments)]
pub(super) async fn wait_for_haex_server(
    stdin: &mut ChildStdin,
    lines: &mut Lines<BufReader<ChildStdout>>,
    startup: &mut HaexStartup,
    context: &DelegateChatContext,
    thread_id: Option<uuid::Uuid>,
    autonomy_mode: AutonomyMode,
    workspace_root: &Path,
) -> Result<(), AdapterError> {
    let waited = tokio::time::timeout(HAEX_STARTUP_TIMEOUT, async {
        while *startup == HaexStartup::Pending {
            match read_line(lines).await.map_err(|error| AdapterError::Http {
                reason: format!("failed to read the start of HaexVault's MCP server: {error}"),
            })? {
                Line::Notification { method, params } => {
                    if let Some(state) = haex_startup_of(&method, &params) {
                        *startup = state;
                    }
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
                Line::Eof => {
                    return Err(AdapterError::Http {
                        reason: "codex app-server exited before HaexVault's MCP server started"
                            .into(),
                    });
                }
                _ => {}
            }
        }
        Ok(())
    })
    .await;
    match waited {
        Ok(result) => result?,
        Err(_) => log::warn!(
            "codex: HaexVault's MCP server did not report its start within {HAEX_STARTUP_TIMEOUT:?}, \
             the turn starts without waiting"
        ),
    }
    if *startup == HaexStartup::Failed {
        log::warn!(
            "codex: HaexVault's MCP server failed to start, the turn runs without its tools"
        );
    }
    Ok(())
}
