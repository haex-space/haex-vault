//! The deny rules on Claude's tool calls: which tools count as network use and which input fields
//! carry a path or a command.

use std::path::Path;

use serde_json::{json, Value};
use tempfile::TempDir;

use super::*;

fn decide(
    category: DenyCategory,
    tool_name: &str,
    input: Value,
    workspace_root: &Path,
) -> ApprovalDecision {
    let request = ApprovalRequestPayload::ClaudeToolCall {
        tool_name: tool_name.to_string(),
        input,
    };
    evaluate_deny_rules(&[category], &request, workspace_root)
}

#[test]
fn network_access_claude_denies_every_tool_not_known_to_be_local() {
    let workspace = TempDir::new().unwrap();
    for tool in [
        "Monitor",
        "PowerShell",
        "REPL",
        "JavaScript",
        "Workflow",
        "SomethingNew",
    ] {
        let input = json!({"command": "curl https://example.com"});
        assert_eq!(
            decide(DenyCategory::NetworkAccess, tool, input, workspace.path()),
            ApprovalDecision::Deny,
            "{tool}"
        );
    }
}

#[test]
fn network_access_claude_allows_local_and_haex_tools() {
    let workspace = TempDir::new().unwrap();
    for tool in ["Edit", "NotebookEdit", "TodoWrite", "mcp__haex__memory_add"] {
        assert_eq!(
            decide(
                DenyCategory::NetworkAccess,
                tool,
                json!({}),
                workspace.path()
            ),
            ApprovalDecision::Allow,
            "{tool}"
        );
    }
}

#[test]
fn claude_path_rules_read_every_field_a_path_can_be_in() {
    let workspace = TempDir::new().unwrap();
    for (tool, input, category) in [
        (
            "NotebookEdit",
            json!({"notebook_path": "/etc/x.ipynb"}),
            DenyCategory::WorkspaceEscape,
        ),
        (
            "Grep",
            json!({"pattern": "key", "path": "~/notes"}),
            DenyCategory::WorkspaceEscape,
        ),
        (
            "Glob",
            json!({"pattern": "/etc/**"}),
            DenyCategory::WorkspaceEscape,
        ),
        (
            "Grep",
            json!({"pattern": "key", "path": "~/.ssh"}),
            DenyCategory::CredentialPaths,
        ),
        (
            "REPL",
            json!({"code": "open('/home/user/.aws/credentials')"}),
            DenyCategory::CredentialPaths,
        ),
    ] {
        assert_eq!(
            decide(category, tool, input, workspace.path()),
            ApprovalDecision::Deny,
            "{tool}"
        );
    }
}
