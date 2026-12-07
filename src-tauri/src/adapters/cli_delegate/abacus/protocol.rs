//! The JSON-lines protocol of the program: what one output line means and the lines the adapter writes back.

use super::super::{haex_mcp, web_block};
use serde_json::{json, Value};

/// What one line of the program's output means to the adapter.
#[derive(Debug, Clone, PartialEq)]
pub(in super::super) enum Line {
    /// `system` / `init`: the mode the program runs in.
    Init { permission_mode: Option<String> },
    /// A piece of the answer.
    Text(String),
    /// An `error` event; the turn's `result` follows.
    EventError(String),
    /// The program used its own server-side web search or page fetch (spec 102 FR-013).
    OwnWeb,
    /// The program asks to run a tool. `input` is what it reports of the call.
    Approval {
        request_id: String,
        tool_name: String,
        input: Value,
    },
    /// The program asks to run a tool of haex-vault's own server, which checks the call against
    /// the agent profile and the chat's approval mode itself.
    HaexTool { request_id: String },
    /// A control request of a kind the adapter does not answer.
    UnknownRequest { request_id: String },
    /// The turn ended.
    Result {
        success: bool,
        text: String,
        message: String,
        prompt_tokens: Option<usize>,
        completion_tokens: Option<usize>,
    },
    /// Anything else: the vendor adds message types between versions.
    Other,
}

/// Whether a `can_use_tool` request is for a tool of haex-vault's server: an MCP call
/// (`endpoint` `mcp_call`) whose `server_id` is [`haex_mcp::SERVER_NAME`], the name the run's MCP
/// config gives it (version 2.10.23, read from its code).
pub(super) fn is_haex_tool(tool: Option<&Value>) -> bool {
    let Some(tool) = tool else {
        return false;
    };
    tool.get("endpoint").and_then(Value::as_str) == Some("mcp_call")
        && tool
            .get("args")
            .and_then(|args| args.get("server_id"))
            .and_then(Value::as_str)
            == Some(haex_mcp::SERVER_NAME)
}

pub(super) fn count(value: Option<&Value>) -> Option<usize> {
    value.and_then(Value::as_u64).map(|n| n as usize)
}

/// Reads one line of the program's stdout. A line that is not JSON, or has a type the adapter does
/// not know, is [`Line::Other`].
pub(in super::super) fn parse_line(line: &str) -> Line {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Line::Other;
    };
    match message.get("type").and_then(Value::as_str) {
        Some("system") if message.get("subtype").and_then(Value::as_str) == Some("init") => {
            Line::Init {
                permission_mode: message
                    .get("permission_mode")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            }
        }
        Some("event") => {
            let event = message.get("event");
            match event.and_then(|e| e.get("type")).and_then(Value::as_str) {
                Some("text_delta") if event.and_then(|e| e.get("subtaskId")).is_none() => event
                    .and_then(|e| e.get("content"))
                    .and_then(Value::as_str)
                    .map_or(Line::Other, |text| Line::Text(text.to_owned())),
                Some("error") => Line::EventError(
                    event
                        .and_then(|e| e.get("error"))
                        .and_then(|e| e.get("message"))
                        .and_then(Value::as_str)
                        .unwrap_or("the tool reported an error")
                        .to_owned(),
                ),
                _ if event.is_some_and(web_block::abacus_own_web_use) => Line::OwnWeb,
                _ => Line::Other,
            }
        }
        Some("control_request") => {
            let Some(request_id) = message.get("request_id").and_then(Value::as_str) else {
                return Line::Other;
            };
            let request = message.get("request");
            if request
                .and_then(|r| r.get("subtype"))
                .and_then(Value::as_str)
                != Some("can_use_tool")
            {
                return Line::UnknownRequest {
                    request_id: request_id.to_owned(),
                };
            }
            // What the program reports of the call. The extraction is tolerant, because the
            // fields are not documented: whatever is missing leaves the name generic and the
            // input the raw request, so the person is still asked and nothing is allowed on its
            // own.
            // Measured (research §12): `request.tool` holds `name` (`read`, `bash`, `write`) and
            // `args`; `displayName` is the program's label.
            let call = request.and_then(|r| r.get("request"));
            let tool = call.and_then(|c| c.get("tool"));
            if is_haex_tool(tool) {
                return Line::HaexTool {
                    request_id: request_id.to_owned(),
                };
            }
            let tool_name = call
                .and_then(|c| c.get("tool_name").or_else(|| c.get("toolName")))
                .or_else(|| tool.and_then(|t| t.get("name")))
                .or_else(|| call.and_then(|c| c.get("displayName")))
                .and_then(Value::as_str)
                .unwrap_or("Abacus tool")
                .to_owned();
            let input = call
                .and_then(|c| c.get("tool_input").or_else(|| c.get("toolInput")))
                .or_else(|| tool.and_then(|t| t.get("args")))
                .or(call)
                .cloned()
                .unwrap_or(Value::Null);
            Line::Approval {
                request_id: request_id.to_owned(),
                tool_name,
                input,
            }
        }
        Some("result") => {
            let success = message.get("is_error").and_then(Value::as_bool) == Some(false)
                && message.get("subtype").and_then(Value::as_str) == Some("success");
            let text = message
                .get("result")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let first_error = message
                .get("errors")
                .and_then(Value::as_array)
                .and_then(|errors| errors.first())
                .and_then(Value::as_str)
                .map(str::to_owned);
            let usage = message.get("token_usage");
            Line::Result {
                success,
                message: first_error.unwrap_or_else(|| text.clone()),
                text,
                prompt_tokens: count(usage.and_then(|u| u.get("inputTokens"))),
                completion_tokens: count(usage.and_then(|u| u.get("outputTokens"))),
            }
        }
        _ => Line::Other,
    }
}

/// The `control_response` that answers the `can_use_tool` request `request_id`.
pub(in super::super) fn approval_answer(request_id: &str, allow: bool) -> Value {
    json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request_id,
            "response": { "decision": if allow { "accept" } else { "reject" } },
        },
    })
}

/// The `control_response` that declines a request the adapter does not answer.
pub(super) fn unsupported_answer(request_id: &str) -> Value {
    json!({
        "type": "control_response",
        "response": {
            "subtype": "error",
            "request_id": request_id,
            "error": "not supported by this host",
        },
    })
}

/// The `user` line that starts the turn.
pub(in super::super) fn user_line(prompt: &str) -> Value {
    json!({ "type": "user", "message": { "role": "user", "content": prompt } })
}
