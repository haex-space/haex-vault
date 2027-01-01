use std::cell::Cell;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::session::{ActiveSession, ChatState, ModelLoadStatus};
use super::tools::{ApprovalDecision, RiskClass, Tool, ToolResult};
use crate::adapters::types::{AdapterStream, ChatRequest};
use crate::adapters::{AdapterError, ProviderAdapter, ProviderModel};
use crate::storage::providers::ProviderKind;

#[test]
fn load_ids_are_monotonic_within_a_vault_generation() {
    let chat = ChatState::new();
    let generation = chat.vault_generation();
    let (first_generation, first_load) = chat.begin_model_load();
    let (second_generation, second_load) = chat.begin_model_load();

    assert_eq!(first_generation, generation);
    assert_eq!(second_generation, generation);
    assert!(second_load > first_load);
}

#[test]
fn vault_generation_invalidates_old_status_updates() {
    let chat = ChatState::new();
    let (old_generation, old_load) = chat.begin_model_load();
    assert!(chat.set_model_loading(
        old_generation,
        old_load,
        "old-model".into(),
        "Old model".into(),
        "loading".into(),
        None,
    ));

    let new_generation = chat.bump_vault_generation();
    let (current_generation, current_load) = chat.begin_model_load();

    assert!(new_generation > old_generation);
    assert_eq!(current_generation, new_generation);
    assert!(!chat.set_model_ready(
        old_generation,
        old_load,
        "old-model".into(),
        "Old model".into(),
    ));
    assert!(chat.set_model_loading(
        current_generation,
        current_load,
        "new-model".into(),
        "New model".into(),
        "loading".into(),
        None,
    ));
    assert!(matches!(
        chat.model_load_status(),
        ModelLoadStatus::Loading {
            vault_generation,
            load_id,
            ..
        } if vault_generation == new_generation && load_id == current_load
    ));
}

#[test]
fn close_invalidates_a_model_load_before_its_session_publication() {
    let chat = ChatState::new();
    let (generation, load_id) = chat.begin_model_load();
    let published = Cell::new(false);

    chat.reset_for_close();

    let result = chat.publish_model_ready_with(
        generation,
        load_id,
        false,
        "late-model".into(),
        "Late model".into(),
        || published.set(true),
    );
    assert!(result.is_none());
    assert!(
        !published.get(),
        "a closed Vault cannot install a model session"
    );
    assert!(chat.session.lock().unwrap().is_none());
}

#[test]
fn stale_load_id_cannot_replace_newer_load_in_same_vault() {
    let chat = ChatState::new();
    let (generation, old_load) = chat.begin_model_load();
    let (_, new_load) = chat.begin_model_load();

    assert!(!chat.set_model_ready(generation, old_load, "old-model".into(), "Old model".into(),));
    assert!(chat.set_model_ready(generation, new_load, "new-model".into(), "New model".into(),));
}

#[test]
fn a_newer_load_stops_a_publication_unless_it_is_an_activation() {
    let chat = ChatState::new();
    let (generation, old_load) = chat.begin_model_load();
    chat.begin_model_load();
    let publish = |generation, activation| {
        let name = || "Old model".to_string();
        chat.publish_model_ready_with(generation, old_load, activation, name(), name(), || ())
    };

    assert_eq!(publish(generation, false), None);
    assert_eq!(publish(generation, true), Some(((), false)));
    assert!(
        matches!(chat.model_load_status(), ModelLoadStatus::Idle { .. }),
        "the status stays the newer load's"
    );

    chat.bump_vault_generation();
    assert_eq!(publish(generation, true), None, "a closed vault ends it");
}

struct IdleAdapter;

#[async_trait]
impl ProviderAdapter for IdleAdapter {
    async fn list_models(&self) -> Result<Vec<ProviderModel>, AdapterError> {
        Ok(Vec::new())
    }

    async fn stream_chat(&self, _request: ChatRequest) -> Result<AdapterStream, AdapterError> {
        std::future::pending().await
    }
}

struct McpLikeTool;

#[async_trait]
impl Tool for McpLikeTool {
    fn name(&self) -> &str {
        "mcp_search"
    }
    fn description(&self) -> &str {
        "a tool a connected server contributed"
    }
    fn source(&self) -> &'static str {
        "mcp"
    }
    fn input_schema(&self) -> Value {
        serde_json::json!({ "type": "object" })
    }
    fn risk_class(&self) -> RiskClass {
        RiskClass::Safe
    }
    async fn execute(&self, _input: Value, _cancel: CancellationToken) -> ToolResult {
        ToolResult::ok("")
    }
}

/// Fills every slot a vault session can leave behind and returns a weak handle on the adapter,
/// so a test can see the adapter go away, plus the stream that keeps the generation task alive.
fn fill_session(
    chat: &ChatState,
) -> (
    std::sync::Weak<IdleAdapter>,
    AdapterStream,
    crate::chat::turn_control::TurnPermit,
) {
    let adapter = Arc::new(IdleAdapter);
    let weak = Arc::downgrade(&adapter);
    *chat.session.lock().unwrap() = Some(ActiveSession {
        model_id: "vault-model".into(),
        provider_id: None,
        provider_kind: ProviderKind::Local,
        adapter,
        tokenizer_repo: String::new(),
        context_window: None,
        engine: None,
    });

    let (_tx, rx) = mpsc::unbounded_channel();
    let task = tokio::spawn(std::future::pending::<()>());
    let stream = AdapterStream::new(rx, task.abort_handle());
    let turn_id = Uuid::new_v4();
    let permit = chat
        .begin_turn(turn_id, None, CancellationToken::new())
        .expect("the turn gets its slot");
    chat.turns.set_generation(turn_id, stream.abort_handle());

    let (sender, _receiver) = oneshot::channel::<ApprovalDecision>();
    chat.pending_tool_approvals
        .lock()
        .unwrap()
        .insert(Uuid::new_v4(), sender.into());
    chat.cancelled_tool_approvals
        .lock()
        .unwrap()
        .insert(Uuid::new_v4());
    chat.tool_registry
        .lock()
        .unwrap()
        .register(Arc::new(McpLikeTool));
    (weak, stream, permit)
}

fn registered_tool_names(chat: &ChatState) -> Vec<String> {
    chat.tool_registry
        .lock()
        .unwrap()
        .iter()
        .map(|tool| tool.name().to_string())
        .collect()
}

#[tokio::test]
async fn reset_for_close_leaves_nothing_of_the_vault_session_behind() {
    let chat = ChatState::new();
    let (adapter, _stream, _permit) = fill_session(&chat);
    assert!(adapter.upgrade().is_some());
    assert!(registered_tool_names(&chat).contains(&"mcp_search".to_string()));

    chat.reset_for_close();

    assert!(chat.session.lock().unwrap().is_none());
    assert!(
        adapter.upgrade().is_none(),
        "the adapter, and whatever it holds, must be dropped"
    );
    assert!(
        !chat.turns.any_running(),
        "every turn's slot is forgotten with its stream handle and token"
    );
    assert!(chat.pending_tool_approvals.lock().unwrap().is_empty());
    assert!(chat.cancelled_tool_approvals.lock().unwrap().is_empty());
    assert_eq!(
        registered_tool_names(&chat),
        vec!["run_command".to_string()],
        "only the always-present host-CLI tool remains"
    );
}

#[tokio::test]
async fn reset_for_close_is_idempotent() {
    let chat = ChatState::new();
    let (_adapter, _stream, _permit) = fill_session(&chat);

    chat.reset_for_close();
    chat.reset_for_close();

    assert!(chat.session.lock().unwrap().is_none());
    assert_eq!(
        registered_tool_names(&chat),
        vec!["run_command".to_string()]
    );
}

#[test]
fn reset_for_close_on_a_fresh_state_changes_nothing() {
    let chat = ChatState::new();

    chat.reset_for_close();

    assert!(chat.session.lock().unwrap().is_none());
    assert_eq!(
        registered_tool_names(&chat),
        vec!["run_command".to_string()]
    );
}

#[test]
fn a_new_tool_check_ends_the_one_before_and_closing_ends_the_last() {
    let chat = ChatState::new();
    let first = chat.begin_tool_check();
    let second = chat.begin_tool_check();
    assert!(first.is_cancelled(), "one check at a time");
    assert!(!second.is_cancelled());
    chat.cancel_tool_check();
    assert!(second.is_cancelled());
    // Idempotent, and the vault close ends a check as well.
    chat.cancel_tool_check();
    let third = chat.begin_tool_check();
    chat.reset_for_close();
    assert!(third.is_cancelled());
}

#[test]
fn run_command_is_offered_only_where_the_device_runs_commands() {
    let children = crate::vault_gate::ChildRegistry::default();
    assert!(super::session::host_tools(&children, true)
        .get("run_command")
        .is_some());
    assert!(super::session::host_tools(&children, false)
        .get("run_command")
        .is_none());
}

/// A model as a session or the local slot holds it. `local` models carry no provider.
fn model(id: &str, local: bool) -> (std::sync::Weak<IdleAdapter>, ActiveSession) {
    let adapter = Arc::new(IdleAdapter);
    let weak = Arc::downgrade(&adapter);
    let session = ActiveSession {
        model_id: id.into(),
        provider_id: (!local).then(Uuid::new_v4),
        provider_kind: if local {
            ProviderKind::Local
        } else {
            ProviderKind::ApiKey
        },
        adapter,
        tokenizer_repo: String::new(),
        context_window: None,
        engine: local.then_some("llama.cpp"),
    };
    (weak, session)
}

#[test]
fn the_local_slot_is_apart_from_the_session() {
    let chat = ChatState::new();
    let (_weak, local) = model("qwen3-4b", true);

    chat.replace_local_model(Some(local));

    assert_eq!(
        chat.local_model().map(|m| m.model_id).as_deref(),
        Some("qwen3-4b")
    );
    assert!(
        chat.session.lock().unwrap().is_none(),
        "activating a local model chooses nothing for the chat"
    );
}

#[test]
fn a_session_shares_the_engine_of_the_active_local_model() {
    let chat = ChatState::new();
    let (_weak, local) = model("qwen3-4b", true);
    let engine = Arc::clone(&local.adapter);
    chat.replace_local_model(Some(local));

    let session = chat
        .session_for_local_model("qwen3-4b")
        .expect("the model is active");

    assert!(Arc::ptr_eq(&session.adapter, &engine), "no second engine");
    assert!(
        chat.session_for_local_model("qwen3.5-4b").is_none(),
        "only the active model can be chosen"
    );
}

#[test]
fn replacing_the_active_model_ends_a_session_that_ran_the_old_one() {
    let chat = ChatState::new();
    let (old, local) = model("qwen3-4b", true);
    chat.replace_local_model(Some(local));
    *chat.session.lock().unwrap() = chat.session_for_local_model("qwen3-4b");
    let (_new, next) = model("qwen3.5-4b", true);

    chat.replace_local_model(Some(next));

    assert!(chat.session.lock().unwrap().is_none());
    assert!(
        old.upgrade().is_none(),
        "the old engine must be freed, not kept alive by the session"
    );
}

#[test]
fn installing_the_very_engine_again_keeps_the_session() {
    let chat = ChatState::new();
    let (_weak, local) = model("qwen3-4b", true);
    chat.replace_local_model(Some(local));
    *chat.session.lock().unwrap() = chat.session_for_local_model("qwen3-4b");
    let same = chat.local_model();

    chat.replace_local_model(same);

    assert!(chat.session.lock().unwrap().is_some());
}

#[test]
fn a_new_engine_of_the_same_model_ends_the_session_on_the_old_one() {
    let chat = ChatState::new();
    let (old, local) = model("qwen3-4b", true);
    chat.replace_local_model(Some(local));
    *chat.session.lock().unwrap() = chat.session_for_local_model("qwen3-4b");
    let (_again, same_id) = model("qwen3-4b", true);

    chat.replace_local_model(Some(same_id));

    assert!(
        chat.session.lock().unwrap().is_none(),
        "the session would keep running the old engine"
    );
    assert!(old.upgrade().is_none(), "no second engine stays in memory");
}

#[test]
fn unloading_ends_a_session_that_ran_the_local_model_and_frees_the_engine() {
    let chat = ChatState::new();
    let (weak, local) = model("qwen3-4b", true);
    chat.replace_local_model(Some(local));
    *chat.session.lock().unwrap() = chat.session_for_local_model("qwen3-4b");

    chat.replace_local_model(None);

    assert!(chat.local_model().is_none());
    assert!(chat.session.lock().unwrap().is_none());
    assert!(weak.upgrade().is_none());
}

#[test]
fn a_provider_session_survives_every_change_of_the_local_model() {
    let chat = ChatState::new();
    let (_api, remote) = model("provider:claude", false);
    *chat.session.lock().unwrap() = Some(remote);
    let (_weak, local) = model("qwen3-4b", true);

    chat.replace_local_model(Some(local));
    chat.replace_local_model(None);

    assert_eq!(
        chat.session
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.model_id.as_str()),
        Some("provider:claude")
    );
}

#[test]
fn closing_the_vault_frees_the_active_local_model() {
    let chat = ChatState::new();
    let (weak, local) = model("qwen3-4b", true);
    chat.replace_local_model(Some(local));

    chat.reset_for_close();

    assert!(chat.local_model().is_none());
    assert!(weak.upgrade().is_none());
}
