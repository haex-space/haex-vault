//! Spec 072 US9 (T155): a message the person sends into a running turn is stored after the tool round
//! and before the next model call, never lost and never stored twice. Uses the scripted adapter and
//! tool of `tests/common/tool_loop_fixture.rs`; the turn's slot is registered by `spawn_turn`, so an
//! entry can be handed to its inbox exactly like `chat_inject_message` does.
//!
//! On a current-thread runtime a spawned turn does not run until the test awaits, so an entry
//! injected right after `spawn_turn` is in the inbox before the turn starts.

#[allow(dead_code)]
#[path = "common/tool_loop_fixture.rs"]
mod tool_loop_fixture;
use tool_loop_fixture::*;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use haex_crdt::Database;
use haex_lib::adapters::types::{Attachment, AttachmentKind, ChatRole, ToolCall as LlmToolCall};
use haex_lib::adapters::StreamChunk;
use haex_lib::chat::send_admission::derive_message_ids;
use haex_lib::chat::session::ChatState;
use haex_lib::chat::tools::{ApprovalDecision, RiskClass};
use haex_lib::chat::turn::inbox::{AttachmentReader, Entry, ReadAttachments};
use haex_lib::chat::turn_slots::Injection;
use haex_lib::files::PickedFile;
use haex_lib::storage::chat_messages::{self as msg_store, ChatMessage, FinishReason, MessageRole};
use haex_lib::storage::preferences::{self, PrefScope};
use haex_lib::storage::query;
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::task::JoinHandle;
use uuid::Uuid;

#[path = "chat_tool_loop_inject/interruptions.rs"]
mod interruptions;
#[path = "chat_tool_loop_inject/storing.rs"]
mod storing;

type Events = UnboundedReceiver<(String, Value)>;

struct Turn {
    thread_id: Uuid,
    assistant_message_id: Uuid,
    handle: Option<JoinHandle<()>>,
    events: Events,
    seen: Vec<(String, Value)>,
    requests: Arc<Mutex<Vec<haex_lib::adapters::types::ChatRequest>>>,
}

impl Turn {
    async fn join(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.await.unwrap();
        }
        while let Ok(event) = self.events.try_recv() {
            self.seen.push(event);
        }
    }

    /// Waits for the next event of a name and returns its payload; earlier events are kept in `seen`.
    async fn next(&mut self, name: &str) -> Value {
        loop {
            let (got, payload) = tokio::time::timeout(Duration::from_secs(10), self.events.recv())
                .await
                .unwrap_or_else(|_| {
                    panic!(
                        "no `{name}` in time; events so far: {:?}",
                        self.seen.iter().map(|(n, _)| n).collect::<Vec<_>>()
                    )
                })
                .expect("an event must arrive");
            self.seen.push((got.clone(), payload.clone()));
            if got == name {
                return payload;
            }
        }
    }

    fn names(&self) -> Vec<&str> {
        self.seen.iter().map(|(name, _)| name.as_str()).collect()
    }

    fn injected(&self) -> Vec<&Value> {
        self.seen
            .iter()
            .filter(|(name, _)| name == "chat-message-injected")
            .map(|(_, payload)| payload)
            .collect()
    }

    fn rows(&self, db: &Database) -> Vec<ChatMessage> {
        let thread = self.thread_id;
        query::read(db, move |r| msg_store::list_messages(r, thread)).unwrap()
    }
}

fn done() -> StreamChunk {
    StreamChunk::Done {
        finish_reason: Some("end_turn".to_string()),
        prompt_tokens: Some(1),
        completion_tokens: Some(1),
        ttft_ms: Some(1),
        total_ms: 1,
    }
}

fn tool_call(id: &str) -> Vec<Result<StreamChunk, haex_lib::adapters::StreamError>> {
    vec![Ok(StreamChunk::ToolCalls(vec![LlmToolCall {
        id: id.to_string(),
        name: "echo".to_string(),
        input: serde_json::json!({}),
    }]))]
}

fn answer(text: &str) -> Vec<Result<StreamChunk, haex_lib::adapters::StreamError>> {
    vec![
        Ok(StreamChunk::Delta {
            content: text.to_string(),
            reasoning: None,
        }),
        Ok(done()),
    ]
}

fn setup(mode: &str) -> (Database, Arc<ChatState>) {
    let db = open_db();
    set_permission_mode(&db, mode);
    let chat_state = Arc::new(ChatState::new());
    chat_state
        .tool_registry
        .lock()
        .unwrap()
        .register(Arc::new(ScriptedTool {
            name: "echo",
            risk_class: RiskClass::Safe,
            fails: false,
        }));
    (db, chat_state)
}

async fn start(
    db: &Database,
    chat_state: &Arc<ChatState>,
    steps: Vec<Vec<Result<StreamChunk, haex_lib::adapters::StreamError>>>,
) -> Turn {
    let thread_id = Uuid::new_v4();
    let user_message_id = Uuid::new_v4();
    let assistant_message_id = Uuid::new_v4();
    seed_thread(db, thread_id, user_message_id);
    let (adapter, requests) = StubAdapter::recording(steps);
    let session = session_with(adapter).await;
    let request = base_request();
    let stream = session.adapter.stream_chat(request.clone()).await.unwrap();
    let (handle, events) = spawn_turn(
        db.clone(),
        chat_state.clone(),
        session,
        thread_id,
        user_message_id,
        assistant_message_id,
        request,
        stream,
    );
    Turn {
        thread_id,
        assistant_message_id,
        handle: Some(handle),
        events,
        seen: Vec::new(),
        requests,
    }
}

fn plain_reader() -> AttachmentReader {
    Arc::new(|_| ReadAttachments::default())
}

fn entry(text: &str) -> Entry {
    Entry {
        key: Uuid::new_v4(),
        text: text.to_owned(),
        attachments: Vec::new(),
        reader: plain_reader(),
    }
}

fn user_rows(rows: &[ChatMessage]) -> Vec<&ChatMessage> {
    rows.iter()
        .filter(|r| r.role == MessageRole::User)
        .collect()
}

fn roles(rows: &[ChatMessage]) -> Vec<MessageRole> {
    rows.iter().map(|r| r.role).collect()
}
