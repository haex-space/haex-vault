//! The client side of a test agent in the MCP server tests: list changes, the tools it sees and its calls.
#![allow(dead_code, clippy::disallowed_methods)]

use super::WAIT;
use rmcp::model::{CallToolRequestParams, CallToolResult, Tool};
use rmcp::service::{MaybeSendFuture, NotificationContext, Peer, RoleClient, RunningService};
use rmcp::ClientHandler;
use serde_json::Value;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

pub type Agent = RunningService<RoleClient, AgentClient>;

/// The client side of a test agent: it counts `notifications/tools/list_changed`.
#[derive(Clone)]
pub struct AgentClient {
    pub(super) list_changed: Arc<watch::Sender<u64>>,
}

impl Default for AgentClient {
    fn default() -> Self {
        Self {
            list_changed: Arc::new(watch::channel(0).0),
        }
    }
}

impl AgentClient {
    /// Moves on with every `notifications/tools/list_changed` from now on.
    pub fn list_changes(&self) -> watch::Receiver<u64> {
        self.list_changed.subscribe()
    }
}

impl ClientHandler for AgentClient {
    fn on_tool_list_changed(
        &self,
        _context: NotificationContext<RoleClient>,
    ) -> impl Future<Output = ()> + MaybeSendFuture + '_ {
        self.list_changed.send_modify(|count| *count += 1);
        std::future::ready(())
    }
}

/// Waits for the next `notifications/tools/list_changed` on `changes`.
pub async fn next_list_change(changes: &mut watch::Receiver<u64>) {
    tokio::time::timeout(WAIT, changes.changed())
        .await
        .expect("tools/list_changed in time")
        .expect("the agent is connected");
}

/// The tool names an agent sees now.
pub async fn tool_names(agent: &Agent) -> Vec<String> {
    let tools: Vec<Tool> = agent.list_all_tools().await.expect("tools/list");
    let mut names: Vec<String> = tools.iter().map(|tool| tool.name.to_string()).collect();
    names.sort();
    names
}

/// Waits until the agent sees at least one tool.
pub async fn wait_for_tools(agent: &Agent) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while tool_names(agent).await.is_empty() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the agent got no tools in time"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub async fn call(agent: &Peer<RoleClient>, tool: &str) -> CallToolResult {
    agent
        .call_tool(CallToolRequestParams::new(tool.to_owned()))
        .await
        .expect("tools/call")
}

pub async fn call_with(agent: &Peer<RoleClient>, tool: &str, arguments: Value) -> CallToolResult {
    let arguments = arguments.as_object().cloned().unwrap_or_default();
    agent
        .call_tool(CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments))
        .await
        .expect("tools/call")
}

/// `structuredContent.code` of a refused call.
pub fn error_code(result: &CallToolResult) -> Option<String> {
    if result.is_error != Some(true) {
        return None;
    }
    result
        .structured_content
        .as_ref()
        .and_then(|value| value["code"].as_str())
        .map(str::to_owned)
}
