//! Spec 072 US9: the wire shape of the injection commands (contracts/ipc.md "Message queue").

use std::sync::Arc;

use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{
    admit, Admission, InjectMessageArgs, InjectMessageResult, InjectOutcome, WithdrawInjectionArgs,
};
use crate::chat::session::ChatState;
use crate::chat::turn_slots::Injection;
use crate::passwords::test_support::open_test_vault;
use crate::storage::chat_messages::{self as msg_store, ChatMessage, FinishReason, MessageRole};
use crate::storage::chat_threads::{self as thread_store, ChatThread};
use crate::vault_gate::{VaultDb, VaultGate};

#[test]
fn the_arguments_are_read_in_camel_case_and_attachments_default_to_none() {
    let key = "5d9b9f0e-1f3a-4f4e-9d3e-7d3f0a0b1c2d";
    let thread = "0a4d9c8e-6f35-4a5e-8c54-3a77dd0b6b11";
    let args: InjectMessageArgs = serde_json::from_value(json!({
        "threadId": thread,
        "text": "und noch eine Seite",
        "idempotencyKey": key,
    }))
    .expect("args");

    assert_eq!(args.text, "und noch eine Seite");
    assert!(args.attachments.is_empty());
    assert_eq!(args.idempotency_key.to_string(), key);
    assert_eq!(args.thread_id.to_string(), thread);

    let with_file: InjectMessageArgs = serde_json::from_value(json!({
        "threadId": thread,
        "text": "mit Datei",
        "attachments": [{ "path": "/tmp/a.txt" }],
        "idempotencyKey": key,
    }))
    .expect("args with a file");
    assert_eq!(with_file.attachments.len(), 1);
}

#[test]
fn the_outcome_is_named_as_the_contract_says() {
    let taken = serde_json::to_value(InjectMessageResult {
        outcome: InjectOutcome::TakenIn,
    })
    .unwrap();
    let none = serde_json::to_value(InjectMessageResult {
        outcome: InjectOutcome::NoRunningTurn,
    })
    .unwrap();

    assert_eq!(taken, json!({ "outcome": "takenIn" }));
    assert_eq!(none, json!({ "outcome": "noRunningTurn" }));
}

#[test]
fn the_host_answer_maps_to_the_two_outcomes() {
    assert_eq!(
        InjectOutcome::from(Injection::TakenIn),
        InjectOutcome::TakenIn
    );
    assert_eq!(
        InjectOutcome::from(Injection::NoRunningTurn),
        InjectOutcome::NoRunningTurn
    );
}

#[test]
fn a_withdrawal_names_only_the_key() {
    let args: WithdrawInjectionArgs = serde_json::from_value(json!({
        "idempotencyKey": "5d9b9f0e-1f3a-4f4e-9d3e-7d3f0a0b1c2d",
    }))
    .expect("args");
    assert_eq!(
        args.idempotency_key.to_string(),
        "5d9b9f0e-1f3a-4f4e-9d3e-7d3f0a0b1c2d"
    );
}

/// A vault whose thread holds one stored user message made with `key`.
fn vault_with_stored_message(thread: Uuid, key: Uuid) -> (tempfile::TempDir, VaultDb) {
    let (dir, database) = open_test_vault();
    database
        .write(|tx| {
            thread_store::insert_thread(
                tx,
                &ChatThread {
                    id: thread,
                    title: "queue".into(),
                    last_provider_id: None,
                    last_model_id: None,
                    created_at: 0,
                    updated_at: 0,
                    origin: None,
                },
            )?;
            msg_store::insert_message(
                tx,
                &ChatMessage {
                    id: Uuid::new_v4(),
                    thread_id: thread,
                    parent_id: None,
                    role: MessageRole::User,
                    content: "stored".into(),
                    provider_id: None,
                    model_id: None,
                    prompt_tokens: None,
                    completion_tokens: None,
                    finish_reason: Some(FinishReason::Complete),
                    created_at: 1,
                    idempotency_key: Some(key.to_string()),
                    tool_name: None,
                    tool_call_id: None,
                    tool_input: None,
                    tool_is_error: None,
                    tool_source: None,
                    autonomy_mode: None,
                    tool_origin: None,
                },
            )
            .map(|_| ())
        })
        .expect("seeded");
    let db = VaultGate::new()
        .vault_db(Arc::new(database))
        .expect("a vault handle");
    (dir, db)
}

/// FR-098: a retry of a message that is in the history answers _taken in_ although its turn has ended.
#[tokio::test]
async fn a_stored_key_is_taken_in_even_when_no_turn_runs() {
    let (thread, key) = (Uuid::new_v4(), Uuid::new_v4());
    let (_dir, db) = vault_with_stored_message(thread, key);
    let chat = ChatState::new();

    assert_eq!(
        admit(&chat, &db, thread, key).await.unwrap(),
        Admission::Stored
    );
}

#[tokio::test]
async fn a_fresh_key_without_a_running_turn_is_a_plain_queue_entry() {
    let (thread, key) = (Uuid::new_v4(), Uuid::new_v4());
    let (_dir, db) = vault_with_stored_message(thread, key);
    let chat = ChatState::new();

    assert_eq!(
        admit(&chat, &db, thread, Uuid::new_v4()).await.unwrap(),
        Admission::NoRunningTurn
    );
}

#[tokio::test]
async fn a_fresh_key_meets_the_turn_running_in_its_conversation_only() {
    let (thread, key) = (Uuid::new_v4(), Uuid::new_v4());
    let (_dir, db) = vault_with_stored_message(thread, key);
    let chat = ChatState::new();
    let _permit = chat
        .begin_turn(Uuid::new_v4(), Some(thread), CancellationToken::new())
        .expect("the turn gets its slot");

    assert_eq!(
        admit(&chat, &db, thread, Uuid::new_v4()).await.unwrap(),
        Admission::Running { model_id: None }
    );
    assert_eq!(
        admit(&chat, &db, Uuid::new_v4(), Uuid::new_v4())
            .await
            .unwrap(),
        Admission::NoRunningTurn
    );
}
