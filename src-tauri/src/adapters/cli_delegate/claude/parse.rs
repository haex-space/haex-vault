//! Reads the `stream-json` output of `claude -p`: what one line means for the stream, without any I/O.

use super::super::subagents;
use crate::adapters::types::{StreamChunk, StreamError};

/// What one `stream-json` line means for the stream. `pub(in super::super)` so
/// `claude_tests.rs` can exercise it directly without spawning a real
/// process (tasks.md T011).
pub(in super::super) enum LineOutcome {
    /// Nothing worth surfacing (a system/status event, a tool-related
    /// event this feature doesn't model, an empty line).
    Ignore,
    Chunk(StreamChunk),
    /// Either a malformed/unparseable line (a well-formed `claude` never
    /// emits one, so seeing one means something genuinely went wrong —
    /// a truncated write, a version mismatch) or a `result` line
    /// reporting `is_error: true`.
    Error(StreamError),
}

/// Every `tool_use`-typed content block's `id` in a stream-json
/// `message.content` array (research.md §2 shape).
pub(super) fn tool_use_ids(content: &serde_json::Value) -> Vec<String> {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block.get("type").and_then(|t| t.as_str()) == Some("tool_use"))
        .filter_map(|block| block.get("id").and_then(|id| id.as_str()))
        .map(str::to_string)
        .collect()
}

/// Every `tool_result`-typed content block's `tool_use_id` in a
/// stream-json `message.content` array (research.md §2 shape).
pub(super) fn tool_result_ids(content: &serde_json::Value) -> Vec<String> {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block.get("type").and_then(|t| t.as_str()) == Some("tool_result"))
        .filter_map(|block| block.get("tool_use_id").and_then(|id| id.as_str()))
        .map(str::to_string)
        .collect()
}

/// Pure NDJSON-line parser — no I/O, so it's directly unit-testable
/// (tasks.md T011) against the real event shapes captured in
/// research.md §1. `ttft_ms` is `Some` only the first time a `Delta` is
/// produced (time-to-first-token), computed by the caller from `start`.
/// `tracker` accumulates sub-agent activity across the whole invocation
/// (research.md §2, spec 011-composer-toolbar-parity) — owned by the
/// caller, threaded through one line at a time so this function stays a
/// pure, directly unit-testable parser (tasks.md T011's own rationale).
pub(in super::super) fn parse_line(
    line: &str,
    ttft_ms: Option<u64>,
    total_ms: u64,
    tracker: &mut subagents::Tracker,
) -> LineOutcome {
    if line.trim().is_empty() {
        return LineOutcome::Ignore;
    }
    let value: serde_json::Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return LineOutcome::Error(StreamError::Internal(format!("invalid JSON line: {e}")))
        }
    };
    match value.get("type").and_then(|v| v.as_str()) {
        Some("assistant") | Some("user") => {
            let message_type = value.get("type").and_then(|v| v.as_str());
            let parent_tool_use_id = value.get("parent_tool_use_id").and_then(|v| v.as_str());
            let content = value
                .pointer("/message/content")
                .cloned()
                .unwrap_or_default();
            let event = if let Some(parent_id) = parent_tool_use_id {
                // Any message belonging to a sub-agent — including its very
                // first ("prompt") message — confirms that its parent
                // tool_use id spawned one (research.md §2).
                let event = tracker.observe_parent_reference(parent_id);
                if message_type == Some("assistant") {
                    // Sub-agents can dispatch further agents. Register those
                    // ids before their first child message references them,
                    // while preserving the promotion event for this line.
                    tracker.observe_top_level_tool_use(&tool_use_ids(&content));
                }
                event
            } else if message_type == Some("assistant") {
                tracker.observe_top_level_tool_use(&tool_use_ids(&content));
                subagents::TrackerEvent::None
            } else {
                // Rare (multiple sub-agents in the same batch finishing on
                // the same stream-json line): keep the last real update —
                // still the correct, current active count either way.
                let mut event = subagents::TrackerEvent::None;
                for id in tool_result_ids(&content) {
                    let this_event = tracker.observe_tool_result(&id);
                    if !matches!(this_event, subagents::TrackerEvent::None) {
                        event = this_event;
                    }
                }
                event
            };
            match event {
                subagents::TrackerEvent::Update {
                    active_count,
                    batch_size,
                } => LineOutcome::Chunk(StreamChunk::AgentActivity {
                    active_count,
                    batch_size,
                }),
                subagents::TrackerEvent::None => LineOutcome::Ignore,
            }
        }
        Some("stream_event") => {
            let Some(delta) = value
                .get("event")
                .filter(|e| e.get("type").and_then(|t| t.as_str()) == Some("content_block_delta"))
                .and_then(|e| e.get("delta"))
            else {
                return LineOutcome::Ignore;
            };
            let delta_type = delta.get("type").and_then(|t| t.as_str());
            let text = delta.get("text").and_then(|t| t.as_str());
            match (delta_type, text) {
                (Some("text_delta"), Some(text)) => LineOutcome::Chunk(StreamChunk::Delta {
                    content: text.to_string(),
                    reasoning: None,
                }),
                (Some("thinking_delta"), Some(text)) => LineOutcome::Chunk(StreamChunk::Delta {
                    content: String::new(),
                    reasoning: Some(text.to_string()),
                }),
                _ => LineOutcome::Ignore,
            }
        }
        Some("result") => {
            let is_error = value
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if is_error {
                let message = value
                    .get("result")
                    .and_then(|v| v.as_str())
                    .unwrap_or("claude reported an error")
                    .to_string();
                return LineOutcome::Error(StreamError::Model(message));
            }
            let usage = value.get("usage");
            let prompt_tokens = usage
                .and_then(|u| u.get("input_tokens"))
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let completion_tokens = usage
                .and_then(|u| u.get("output_tokens"))
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            LineOutcome::Chunk(StreamChunk::Done {
                finish_reason: Some("complete".to_string()),
                prompt_tokens,
                completion_tokens,
                ttft_ms,
                total_ms,
            })
        }
        _ => LineOutcome::Ignore,
    }
}
