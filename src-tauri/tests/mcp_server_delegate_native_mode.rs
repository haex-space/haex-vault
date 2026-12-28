//! SEC-1 of the 2026-12-08 review: a native action called by a delegate runs in the mode that
//! holds when the call is made. An action that confirms itself is let through by the outer gate
//! because its executor asks the user in Manual, so the executor has to see a mode the user has
//! tightened since the delegate started.

#[path = "common/mcp_fixture.rs"]
mod mcp_fixture;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use haex_lib::adapters::cli_delegate::haex_mcp::{HaexAccess, HaexServer};
use haex_lib::adapters::cli_delegate::DelegateVendor;
use haex_lib::agent_profiles::{store, Subject};
use haex_lib::chat::tools::action_tool::AgentActionDef;
use haex_lib::chat::tools::native_action::{NativeCall, NativeError, NativeExecutor, NativeReply};
use haex_lib::chat::tools::permission::PermissionMode;
use haex_lib::mcp_server::grants::{OperateLevel, Rights};
use haex_lib::mcp_server::hello::CloseReason;
use haex_lib::mcp_server::prompts::CallDecision;
use haex_lib::storage::models::{self, IntegrityStatus, ModelRow, SourceKind};
use haex_lib::storage::preferences::{insert_or_update, PrefScope};
use haex_lib::storage::providers::{self, Provider, ProviderCapability, ProviderKind};
use mcp_fixture::*;

const THREAD: Uuid = Uuid::from_u128(0x7e57_0121);
const MODEL: &str = "6f3c0a52-0a47-4c0a-9a61-5d2d1a5b7e01:claude-sonnet";

/// Keeps the mode of every call it got.
#[derive(Default)]
struct Recorder {
    modes: Mutex<Vec<PermissionMode>>,
}

#[async_trait]
impl NativeExecutor for Recorder {
    fn action_ids(&self) -> &'static [&'static str] {
        &["native.change"]
    }

    fn confirming_action_ids(&self) -> &'static [&'static str] {
        &["native.change"]
    }

    fn serves_external_agents(&self) -> bool {
        true
    }

    async fn run(
        &self,
        _action_id: &str,
        _input: Value,
        call: &NativeCall,
        _cancel: &CancellationToken,
    ) -> Result<NativeReply, NativeError> {
        self.modes.lock().expect("modes").push(call.mode);
        Ok(json!({ "native": "done" }).into())
    }
}

fn change_action() -> AgentActionDef {
    serde_json::from_value(json!({
        "toolName": "native_change",
        "actionId": "native.change",
        "description": "A native action that asks the user itself.",
        "inputSchema": { "type": "object" },
        "effect": "destructive",
        "scope": "settings.device",
        "runner": "native",
        "confirmsItself": true,
    }))
    .expect("definition")
}

async fn set_chat_mode(fx: &Fixture, mode: &'static str) {
    fx.db
        .write(move |tx| {
            insert_or_update(tx, PrefScope::Vault, "chat.permission_mode", mode)?;
            Ok(())
        })
        .await
        .expect("set the chat permission mode");
}

/// The start of a delegate whose model may write in `scope`.
async fn access(fx: &Fixture, scope: &str) -> HaexServer {
    let profile = fx
        .profile(Rights {
            operate: [(scope.to_owned(), OperateLevel::Write)]
                .into_iter()
                .collect(),
            ..Default::default()
        })
        .await;
    let provider =
        Uuid::parse_str(MODEL.split(':').next().expect("model provider")).expect("provider id");
    let subject = Subject::Provider(provider);
    fx.db
        .write(move |tx| {
            providers::insert_provider(
                tx,
                &Provider {
                    id: provider,
                    kind: ProviderKind::CliDelegate,
                    adapter: Some("claude".into()),
                    name: "Claude".into(),
                    base_url: None,
                    credentials: None,
                    created_at: 1,
                    capability: ProviderCapability::Chat,
                    enabled: true,
                    display_name: None,
                },
            )?;
            models::upsert_model(
                tx,
                &ModelRow {
                    id: MODEL.into(),
                    provider_id: provider,
                    name: "Claude Sonnet".into(),
                    context_window: None,
                    fetched_at: None,
                    tokenizer_repo: None,
                    hf_repo: None,
                    hf_filename: None,
                    hf_revision: None,
                    hf_revision_ref: None,
                    file_sha256: None,
                    integrity_status: IntegrityStatus::Unknown,
                    source_kind: SourceKind::Provider,
                    capabilities: None,
                },
            )?;
            store::set_membership(tx, &subject, profile)
        })
        .await
        .expect("the model joins");
    fx.delegates
        .server_for(DelegateVendor::Claude, Some(THREAD), MODEL)
        .await
        .expect("a model of the active profile gets HaexVault")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_delegate_s_native_action_sees_the_chat_mode_of_the_call_not_of_the_start() {
    let fx = fixture();
    let recorder = Arc::new(Recorder::default());
    fx.native.add(recorder.clone());
    let mut catalog = test_catalog();
    catalog.push(change_action());
    fx.catalog.replace(catalog);
    set_chat_mode(&fx, "auto").await;
    let server = fx.server().await;
    let haex = access(&fx, "settings.device").await;
    let (agent, _helper) = fx.delegate(&haex.args).await.expect("connected");
    wait_for_tools(&agent).await;

    assert_eq!(error_code(&call(agent.peer(), "native_change").await), None);
    // The user tightens the chat while the delegate runs.
    set_chat_mode(&fx, "manual").await;
    assert_eq!(error_code(&call(agent.peer(), "native_change").await), None);

    assert_eq!(
        *recorder.modes.lock().expect("modes"),
        [PermissionMode::Auto, PermissionMode::Manual],
        "the second call runs in the mode the user set meanwhile"
    );
    server.stop(CloseReason::Disabled).await;
}

/// Spec 126 FR-032: the question may wait for long, so a yes counts under the mode that holds then.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_yes_does_not_run_a_call_that_the_mode_refuses_meanwhile() {
    let mut fx = fixture();
    set_chat_mode(&fx, "auto").await;
    let server = fx.server().await;
    let haex = access(&fx, "chat.write").await;
    let (agent, _helper) = fx.delegate(&haex.args).await.expect("connected");
    wait_for_tools(&agent).await;
    let pending = tokio::spawn({
        let agent = agent.peer().clone();
        async move { call(&agent, "chat_thread_delete").await }
    });
    let (id, _) = fx.next_call().await;
    set_chat_mode(&fx, "plan").await;
    fx.answer_call(&id, CallDecision::Allow);
    let result = pending.await.expect("call");
    assert_eq!(error_code(&result).as_deref(), Some("plan_mode"));
    assert!(fx.window_calls().is_empty(), "{:?}", fx.window_calls());
    server.stop(CloseReason::Disabled).await;
}
