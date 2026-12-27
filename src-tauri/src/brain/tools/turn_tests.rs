//! The model of the running turn as the knowledge base knows it (haex-brain T088).

use std::sync::Arc;

use async_trait::async_trait;

use super::*;
use crate::adapters::types::{AdapterStream, ChatRequest};
use crate::adapters::{AdapterError, ProviderAdapter, ProviderModel};
use crate::chat::session::ActiveSession;
use crate::chat::tools::agent_task::AgentTask;
use crate::model_jobs::test_support::{model_row, provider, store_models};
use crate::passwords::test_support::open_test_vault;
use crate::storage::models::upsert_model;
use crate::storage::providers::ProviderKind;
use crate::vault_gate::VaultGate;

struct Silent;

#[async_trait]
impl ProviderAdapter for Silent {
    async fn list_models(&self) -> Result<Vec<ProviderModel>, AdapterError> {
        Ok(Vec::new())
    }

    async fn stream_chat(&self, _: ChatRequest) -> Result<AdapterStream, AdapterError> {
        unreachable!("no test here asks it")
    }
}

fn session(kind: ProviderKind) -> ActiveSession {
    ActiveSession {
        model_id: "qwen".into(),
        provider_id: None,
        provider_kind: kind,
        adapter: Arc::new(Silent),
        tokenizer_repo: String::new(),
        context_window: None,
        engine: None,
    }
}

fn may(scopes: &[&str]) -> Rights {
    let mut rights = Rights::default();
    for scope in scopes {
        rights
            .operate
            .insert((*scope).to_owned(), OperateLevel::Write);
    }
    rights
}

#[tokio::test]
async fn only_a_profile_that_may_read_gets_the_model_at_an_intake() {
    let model = |kind, scopes: &'static [&'static str]| async move {
        turn_model::within(&session(kind), "remote-qwen", async {
            let identity = ModelIdentity::new("qwen", "qwen", "", "").expect("an identity");
            intake_model(&may(scopes), identity, &CancellationToken::new())
        })
        .await
        .map(|port| port.model.request_model_id)
    };
    let both = &[KNOWLEDGE_READ_SCOPE, KNOWLEDGE_PROPOSE_SCOPE];
    for kind in [ProviderKind::Local, ProviderKind::ApiKey] {
        assert_eq!(model(kind, both).await.as_deref(), Some("remote-qwen"));
    }
    assert_eq!(
        model(ProviderKind::Local, &[KNOWLEDGE_PROPOSE_SCOPE]).await,
        None
    );
    assert_eq!(
        model(ProviderKind::CliDelegate, both).await,
        None,
        "an Abo-Agent would run a session of its own"
    );
    assert!(turn_model::current().is_none(), "only within a turn");
}

#[tokio::test]
async fn a_local_model_is_known_by_its_weights_unless_they_are_not_the_stored_ones() {
    let (_dir, database) = open_test_vault();
    let db = VaultGate::new()
        .vault_db(Arc::new(database))
        .expect("a vault handle");
    let local = provider(ProviderKind::Local, None, None);
    let mut row = model_row(&local, "qwen", None);
    row.id = "qwen".into();
    row.file_sha256 = Some("f1".into());
    store_models(&db, &local, &[]);
    let mut seen = Vec::new();
    for (status, kind) in [
        (IntegrityStatus::Verified, ProviderKind::Local),
        (IntegrityStatus::Untrusted, ProviderKind::Local),
        (IntegrityStatus::Verified, ProviderKind::ApiKey),
    ] {
        row.integrity_status = status;
        let stored = row.clone();
        db.write_blocking(move |tx| upsert_model(tx, &stored))
            .expect("a stored model");
        let task = AgentTask::of_turn("turn", &session(kind));
        let identity = agent_task::within(task, turn_identity(&db)).await;
        seen.push(identity.expect("an identity").weights_fingerprint);
    }
    assert_eq!(seen, ["f1", "", ""]);
}
