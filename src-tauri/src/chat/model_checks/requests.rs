//! The fixed requests of the checks (spec 113, data-model.md): the texts, the example tool and the caps.
//! Nothing here holds data of the person; the example tool exists for the checks only and never runs.

use serde_json::json;

use super::store::Check;
use crate::adapters::types::{ChatMessage, ChatRequest, ChatRole, Sampling, ToolSpec};

/// The name of the example tool.
pub(crate) const TOOL_NAME: &str = "get_weather";

const TOOL_QUESTION: &str = "Use the get_weather tool to check the weather in Paris.";

/// Cap on the answer of the tool check: enough for any call, bounded for a model that rambles.
/// Provisional until the measurement of T033 to T035 (research R4).
const TOOL_CALL_TOKENS: usize = 192;

/// The one example tool of every check.
pub(crate) fn tool() -> ToolSpec {
    ToolSpec {
        name: TOOL_NAME.to_owned(),
        description: "Get the current weather for a city.".to_owned(),
        input_schema: json!({
            "type": "object",
            "properties": {"city": {"type": "string", "description": "The city name."}},
            "required": ["city"],
        }),
    }
}

fn request(
    messages: Vec<ChatMessage>,
    tools: Vec<ToolSpec>,
    reasoning: bool,
    cap: usize,
) -> ChatRequest {
    ChatRequest {
        model_id: String::new(),
        thread_id: None,
        system_prompt: None,
        messages,
        reasoning_requested: reasoning,
        max_new_tokens: Some(cap),
        tools,
        autonomy_mode: Default::default(),
        autonomy_deny: Default::default(),
        reasoning_option: None,
        capabilities: None,
        // Greedy decoding, so two runs of one model give the same answers (FR-002).
        sampling: Sampling::Deterministic,
    }
}

fn user(text: &str) -> ChatMessage {
    ChatMessage {
        role: ChatRole::User,
        content: text.to_owned(),
        attachments: Vec::new(),
    }
}

/// What the tool check asks: one fixed question and the example tool, thinking not requested.
pub(crate) fn tool_call() -> ChatRequest {
    request(
        vec![user(TOOL_QUESTION)],
        vec![tool()],
        false,
        TOOL_CALL_TOKENS,
    )
}

/// Whether the check needs the template to carry tools (it is skipped where the template ignores them).
pub(crate) fn needs_tools(check: Check) -> bool {
    matches!(check, Check::ToolCall | Check::ToolRoundTrip)
}
