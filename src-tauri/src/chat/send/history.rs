//! The conversation as the adapters take it, and what a request asks of reasoning.

use crate::adapters::types::{ChatMessage as LlmMessage, ChatRole, ToolSpec};
use crate::model_capabilities::ModelCapabilities;
use crate::storage::chat_messages::{ChatMessage, MessageRole};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
/// Converts persisted history rows into the adapter-neutral message shape
/// an adapter groups into its own wire format (data-model.md). `System`
/// rows are dropped — `system_prompt` carries system content out of band.
pub(crate) fn history_to_messages(history: &[ChatMessage]) -> Vec<LlmMessage> {
    // Stored rows of a local model can repeat a call id, which a provider refuses: a repeat gets
    // its row id as a suffix, and so does the result that follows it.
    let mut used = HashSet::new();
    let mut latest: HashMap<String, String> = HashMap::new();
    history
        .iter()
        .filter_map(|m| match m.role {
            MessageRole::User => Some(LlmMessage {
                role: ChatRole::User,
                attachments: Vec::new(),
                content: m.content.clone(),
            }),
            MessageRole::Assistant => Some(LlmMessage {
                role: ChatRole::Assistant,
                attachments: Vec::new(),
                content: m.content.clone(),
            }),
            // A summary is shown in the history; a request uses it only through `compact` (spec 086).
            MessageRole::System | MessageRole::Summary => None,
            MessageRole::ToolCall => {
                let input = m
                    .tool_input
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or(Value::Object(Default::default()));
                let stored = m.tool_call_id.clone().unwrap_or_default();
                let id = if used.insert(stored.clone()) {
                    stored.clone()
                } else {
                    format!("{stored}_{}", m.id.simple())
                };
                latest.insert(stored, id.clone());
                Some(LlmMessage {
                    role: ChatRole::ToolCall {
                        id,
                        name: m.tool_name.clone().unwrap_or_default(),
                        input,
                    },
                    attachments: Vec::new(),
                    content: String::new(),
                })
            }
            MessageRole::ToolResult => Some(LlmMessage {
                role: ChatRole::ToolResult {
                    call_id: {
                        let stored = m.tool_call_id.clone().unwrap_or_default();
                        latest.get(&stored).cloned().unwrap_or(stored)
                    },
                    content: m.content.clone(),
                    is_error: m.tool_is_error.unwrap_or(false),
                },
                attachments: Vec::new(),
                content: String::new(),
            }),
        })
        .collect()
}

/// Whether reasoning is requested and shown for this request: the model's
/// cached record says it reasons (spec 012 FR-023), except for Qwen3's native
/// tool-call path, which must run with thinking disabled. The Qwen3
/// tool-calling path deliberately leaves thinking unspecified; enabling it
/// makes Qwen3 prone to spending the whole turn narrating a prospective tool
/// call instead of emitting the structured call. Reasoning stays enabled for
/// ordinary Qwen3 replies and for every other model. A model whose reasoning
/// control is not determined requests none.
pub(crate) fn reasoning_requested_for(
    capabilities: Option<&ModelCapabilities>,
    model_id: &str,
    tools: &[ToolSpec],
) -> bool {
    let is_qwen3_tool_request =
        model_id.to_ascii_lowercase().contains("qwen3") && !tools.is_empty();
    let reasons = capabilities
        .and_then(|c| c.reasoning.as_ref())
        .is_some_and(|control| control.reasons());
    reasons && !is_qwen3_tool_request
}

/// Keeps the requested reasoning option only if this model's cached options
/// offer it (spec 012 FR-013). Anything else — no record, a model without
/// selectable options, an option the provider has since dropped — resolves
/// to `None`, so the model's own default applies and a stale id never
/// reaches a provider.
pub(crate) fn validated_reasoning_option(
    capabilities: Option<&ModelCapabilities>,
    requested: Option<String>,
) -> Option<String> {
    let requested = requested?;
    capabilities
        .and_then(|c| c.reasoning.as_ref())
        .filter(|control| control.offers(&requested))
        .map(|_| requested)
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
