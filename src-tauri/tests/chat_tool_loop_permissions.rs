//! Permission-gating coverage for `run_turn` (`chat/commands.rs`) — Manual
//! and Plan mode prompts, denial, an unanswered request, aborting mid-tool
//! and mid-prompt, two independent pending requests, a mode change while a
//! request is pending, and the leaked-tool-call-tag regression (spec.md
//! User Story 2/3). Also the CI-stable and real-local-model CLI-tool
//! acceptance tests, which exercise this same manual-mode approval path
//! end-to-end. Split out of `chat_tool_loop.rs`; see
//! `tests/common/tool_loop_fixture.rs` for the shared
//! `StubAdapter`/`ScriptedTool`/`spawn_turn` fixture.
//!
//! Concrete split plan, if this grows further: three binaries along the
//! existing test-name grouping — `chat_tool_loop_permission_requests.rs`
//! (`manual_mode_emits_a_permission_request_for_a_safe_tool`,
//! `a_leaked_tool_call_tag_is_stripped_from_the_interim_assistant_text`,
//! `manual_mode_emits_a_permission_request_for_the_risky_cli_tool`,
//! `denying_a_request_produces_an_error_result_and_the_turn_continues`,
//! `an_unanswered_request_leaves_the_turn_waiting_indefinitely`,
//! `plan_mode_blocks_a_risky_tool_without_any_prompt`, ~430 lines),
//! `chat_tool_loop_permission_lifecycle.rs` (the `events_after` helper,
//! `aborting_during_tool_execution_kills_the_process_and_ends_the_turn`,
//! `aborting_a_pending_permission_request_cancels_the_turn_not_denies_it`,
//! `two_independent_risky_calls_each_get_their_own_pending_request`,
//! `a_mode_change_while_pending_only_affects_the_next_tool_use`, ~350
//! lines) and `chat_tool_loop_cli_acceptance.rs`
//! (`ci_e2e_loaded_model_can_request_and_process_a_cli_command`,
//! `a_real_local_model_can_request_and_process_a_cli_command` plus the
//! `#[cfg(feature = "llm-llamacpp")]` imports, ~300 lines).

#[allow(dead_code)]
#[path = "common/tool_loop_fixture.rs"]
mod tool_loop_fixture;
use tool_loop_fixture::*;

use std::sync::Arc;

use haex_lib::adapters::types::{ChatRequest, ToolCall as LlmToolCall, ToolSpec};
use haex_lib::adapters::StreamChunk;
use haex_lib::chat::commands::abort_turn;
use haex_lib::chat::session::ChatState;
use haex_lib::chat::tools::{ApprovalDecision, RiskClass};
use haex_lib::storage::chat_messages::{self as msg_store, FinishReason, MessageRole};
use haex_lib::storage::query;
use serde_json::Value;
use uuid::Uuid;

#[cfg(feature = "llm-llamacpp")]
use haex_lib::adapters::types::{ChatMessage as LlmMessage, ChatRole};
#[cfg(feature = "llm-llamacpp")]
use haex_lib::chat::session::ActiveSession;
#[cfg(feature = "llm-llamacpp")]
use haex_lib::llm::llamacpp::{LlamaCppAdapter, LoadOptions};
#[cfg(feature = "llm-llamacpp")]
use haex_lib::storage::providers::ProviderKind;
#[cfg(feature = "llm-llamacpp")]
use std::env;
#[cfg(feature = "llm-llamacpp")]
use std::path::PathBuf;

#[path = "chat_tool_loop_permissions/aborts.rs"]
mod aborts;
#[path = "chat_tool_loop_permissions/pending_and_modes.rs"]
mod pending_and_modes;
#[path = "chat_tool_loop_permissions/real_model.rs"]
mod real_model;
#[path = "chat_tool_loop_permissions/requests.rs"]
mod requests;

/// Drains whatever is left in `rx` right now without blocking further —
/// used after a turn has already finished to inspect the full event tail.
fn events_after(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<(String, Value)>,
) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    while let Ok(event) = rx.try_recv() {
        out.push(event);
    }
    out
}
