use uuid::Uuid;

use super::history_to_messages;
use crate::adapters::types::ChatRole;
use crate::storage::chat_messages::{ChatMessage, MessageRole};

fn row(role: MessageRole, call_id: &str) -> ChatMessage {
    ChatMessage {
        id: Uuid::new_v4(),
        thread_id: Uuid::nil(),
        parent_id: None,
        role,
        content: String::new(),
        provider_id: None,
        model_id: None,
        prompt_tokens: None,
        completion_tokens: None,
        finish_reason: None,
        created_at: 0,
        idempotency_key: None,
        tool_name: None,
        tool_call_id: Some(call_id.to_owned()),
        tool_input: None,
        tool_is_error: None,
        tool_source: None,
        autonomy_mode: None,
        tool_origin: None,
    }
}

#[test]
fn repeated_call_ids_are_told_apart_and_keep_their_results() {
    let history = [
        row(MessageRole::ToolCall, "call_0"),
        row(MessageRole::ToolResult, "call_0"),
        row(MessageRole::ToolCall, "call_0"),
        row(MessageRole::ToolResult, "call_0"),
    ];
    let ids: Vec<String> = history_to_messages(&history)
        .into_iter()
        .map(|message| match message.role {
            ChatRole::ToolCall { id, .. } => id,
            ChatRole::ToolResult { call_id, .. } => call_id,
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(ids[0], "call_0");
    assert_eq!(ids[1], ids[0]);
    assert_ne!(ids[2], ids[0]);
    assert_eq!(ids[3], ids[2]);
}
