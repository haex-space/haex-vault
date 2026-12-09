//! Answers the requests the server sends to the adapter, including the deny-rule view of an approval call.

use super::super::approval_bridge;
use super::super::autonomy::{ApprovalRequestPayload, AutonomyMode, NetworkContext};
use super::super::DelegateChatContext;
use super::{elicitation_decline, write_message};
use serde_json::{json, Value};
use std::io;
use std::path::Path;
use tokio::process::ChildStdin;

/// Builds the deny-rule evaluator's view of a Codex approval callback
/// (data-model.md): `CodexCommandExecution` when the schema actually
/// carries its required fields (research.md §2: a genuine
/// `item/commandExecution/requestApproval` callback always has `command`
/// and `cwd`), `CodexFileChange` (field-less — research.md §3) for a
/// file-change callback, and `CodexUnevaluable` for anything else —
/// an unrecognized approval kind, or a `commandExecution` callback missing
/// either required field. Defaulting the latter to an empty command used to
/// evaluate as "safe" against every deny category regardless of content;
/// `CodexUnevaluable` instead fails closed like `CodexFileChange` (code
/// review, spec FR-015).
pub(in super::super) fn build_codex_payload(
    method: &str,
    params: &Value,
) -> ApprovalRequestPayload {
    match method {
        "item/commandExecution/requestApproval" => {
            match (
                params.get("command").and_then(Value::as_str),
                // Require an actual string, not just a present key: `Some`
                // on a `null`/object/number `cwd` used to fall through to
                // `cwd: None`, which `WorkspaceEscape` treats as "nothing to
                // check" (allow) rather than "unevaluable" (deny) — code
                // review.
                params.get("cwd").and_then(Value::as_str),
            ) {
                (Some(command), Some(cwd)) => ApprovalRequestPayload::CodexCommandExecution {
                    command: command.to_string(),
                    cwd: Some(cwd.to_string()),
                    network: params
                        .get("networkApprovalContext")
                        .map(|ctx| NetworkContext {
                            host: ctx.get("host").and_then(Value::as_str).map(String::from),
                            protocol: ctx
                                .get("protocol")
                                .and_then(Value::as_str)
                                .map(String::from),
                        }),
                },
                _ => ApprovalRequestPayload::CodexUnevaluable,
            }
        }
        "item/fileChange/requestApproval" => ApprovalRequestPayload::CodexFileChange,
        _ => ApprovalRequestPayload::CodexUnevaluable,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn respond_to_server_request(
    stdin: &mut ChildStdin,
    id: Value,
    method: &str,
    params: Value,
    context: &DelegateChatContext,
    thread_id: Option<uuid::Uuid>,
    autonomy_mode: AutonomyMode,
    workspace_root: &Path,
) -> io::Result<()> {
    // A question of an MCP server is answered in its own shape (`action`, not `decision`). haex-vault's
    // server is set to `approve` and does not ask; anything else asking is not ours to allow.
    if method == "mcpServer/elicitation/request" {
        return write_message(
            stdin,
            &json!({"jsonrpc": "2.0", "id": id, "result": elicitation_decline()}),
        )
        .await;
    }
    let tool_name = match method {
        "item/commandExecution/requestApproval" => "Bash",
        "item/fileChange/requestApproval" => "Edit",
        "item/permissions/requestApproval" => "Permissions",
        _ => "Codex tool",
    };
    let payload = build_codex_payload(method, &params);
    let decision = approval_bridge::request_approval(
        &context.pending_tool_approvals,
        &context.emit,
        context.database.as_ref(),
        &context.deny_rules,
        thread_id,
        autonomy_mode,
        workspace_root,
        tool_name.to_string(),
        params,
        payload,
    )
    .await;
    let decision = match decision {
        crate::chat::tools::ApprovalDecision::Allow => "accept",
        crate::chat::tools::ApprovalDecision::Deny => "decline",
    };
    write_message(
        stdin,
        &json!({"jsonrpc": "2.0", "id": id, "result": {"decision": decision}}),
    )
    .await
}
