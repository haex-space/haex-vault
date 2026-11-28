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

#[tokio::test]
async fn an_injected_message_is_stored_after_the_tool_rows_and_seen_by_the_next_step() {
    let (db, chat_state) = setup("auto");
    let mut turn = start(&db, &chat_state, vec![tool_call("call-1"), answer("done")]).await;
    let injected = entry("und lies auch die zweite Seite");
    let key = injected.key;
    assert_eq!(
        chat_state.turns.inject(turn.thread_id, injected),
        Injection::TakenIn
    );

    turn.join().await;

    let rows = turn.rows(&db);
    assert_eq!(
        roles(&rows),
        [
            MessageRole::User,
            MessageRole::ToolCall,
            MessageRole::ToolResult,
            MessageRole::User,
            MessageRole::Assistant
        ],
        "the message sits after the tool rows and before the answer"
    );
    let stored = &rows[3];
    assert_eq!(stored.content, "und lies auch die zweite Seite");
    assert_eq!(stored.id, derive_message_ids(&key.to_string()).0);
    assert_eq!(
        stored.idempotency_key.as_deref(),
        Some(key.to_string().as_str())
    );
    assert_eq!(
        stored.parent_id,
        Some(rows[2].id),
        "chained after the result"
    );
    assert_eq!(
        rows[4].parent_id,
        Some(stored.id),
        "the answer chains to the injected message"
    );
    assert_eq!(rows[4].finish_reason, Some(FinishReason::Complete));

    // The second model call got it as a plain user message after the tool results (FR-099).
    let requests = turn.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let last = requests[1].messages.last().unwrap();
    assert_eq!(last.role, ChatRole::User);
    assert_eq!(last.content, "und lies auch die zweite Seite");
    assert!(matches!(
        requests[1].messages[requests[1].messages.len() - 2].role,
        ChatRole::ToolResult { .. }
    ));
    drop(requests);

    // The event names the conversation, the row and the key, and comes before the turn's end.
    let events = turn.injected();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["threadId"], turn.thread_id.to_string());
    assert_eq!(events[0]["userMessageId"], stored.id.to_string());
    assert_eq!(events[0]["idempotencyKey"], key.to_string());
    let names = turn.names();
    let injected_at = names
        .iter()
        .position(|n| *n == "chat-message-injected")
        .unwrap();
    let complete_at = names
        .iter()
        .position(|n| *n == "chat-turn-complete")
        .unwrap();
    assert!(injected_at < complete_at, "{names:?}");
}

#[tokio::test]
async fn messages_are_stored_in_the_order_they_came_and_chain_to_each_other() {
    let (db, chat_state) = setup("auto");
    let mut turn = start(&db, &chat_state, vec![tool_call("c1"), answer("ok")]).await;
    for text in ["first", "second", "third"] {
        chat_state.turns.inject(turn.thread_id, entry(text));
    }

    turn.join().await;

    let rows = turn.rows(&db);
    let texts: Vec<_> = user_rows(&rows)
        .iter()
        .skip(1)
        .map(|r| r.content.clone())
        .collect();
    assert_eq!(texts, ["first", "second", "third"]);
    let injected: Vec<&ChatMessage> = user_rows(&rows).into_iter().skip(1).collect();
    assert_eq!(injected[1].parent_id, Some(injected[0].id));
    assert_eq!(injected[2].parent_id, Some(injected[1].id));
    let requests = turn.requests.lock().unwrap();
    let tail: Vec<_> = requests[1]
        .messages
        .iter()
        .rev()
        .take(3)
        .map(|m| m.content.clone())
        .collect();
    assert_eq!(tail, ["third", "second", "first"]);
}

#[tokio::test]
async fn attachments_are_read_when_the_turn_takes_the_message_and_an_unreadable_one_is_named() {
    let (db, chat_state) = setup("auto");
    let mut turn = start(&db, &chat_state, vec![tool_call("c1"), answer("ok")]).await;
    let reads = Arc::new(Mutex::new(Vec::<usize>::new()));
    let seen = reads.clone();
    let reader: AttachmentReader = Arc::new(move |files: Vec<PickedFile>| {
        seen.lock().unwrap().push(files.len());
        ReadAttachments {
            read: vec![Attachment {
                name: "notes.txt".into(),
                kind: AttachmentKind::Text,
                media_type: "text/plain".into(),
                bytes: b"hello".to_vec(),
            }],
            excluded: vec!["gone.png".into()],
        }
    });
    chat_state.turns.inject(
        turn.thread_id,
        Entry {
            key: Uuid::new_v4(),
            text: "mit Datei".into(),
            attachments: vec![
                PickedFile::from("/x/notes.txt"),
                PickedFile::from("/x/gone.png"),
            ],
            reader,
        },
    );
    assert!(
        reads.lock().unwrap().is_empty(),
        "nothing is read when the message is handed over"
    );

    turn.join().await;

    assert_eq!(
        *reads.lock().unwrap(),
        [2],
        "read once, when the turn took it"
    );
    let requests = turn.requests.lock().unwrap();
    let last = requests[1].messages.last().unwrap();
    assert_eq!(last.attachments.len(), 1);
    assert_eq!(last.attachments[0].name, "notes.txt");
    drop(requests);
    assert_eq!(
        turn.injected()[0]["excludedAttachments"],
        serde_json::json!(["gone.png"])
    );
}

#[tokio::test]
async fn a_turn_that_ends_without_another_step_gives_the_entry_back_unstored() {
    let (db, chat_state) = setup("auto");
    let mut turn = start(&db, &chat_state, vec![answer("just an answer")]).await;
    let late = entry("too late for this turn");
    assert_eq!(
        chat_state.turns.inject(turn.thread_id, late),
        Injection::TakenIn,
        "accepted while the turn still runs"
    );

    turn.join().await;

    let rows = turn.rows(&db);
    assert_eq!(user_rows(&rows).len(), 1, "only the person's first message");
    assert!(turn.injected().is_empty(), "nothing was reported");
    assert_eq!(
        chat_state
            .turns
            .inject(turn.thread_id, entry("after the end")),
        Injection::NoRunningTurn
    );
}

#[tokio::test]
async fn a_waiting_approval_is_untouched_and_the_message_is_taken_after_the_round() {
    let (db, chat_state) = setup("manual");
    let mut turn = start(&db, &chat_state, vec![tool_call("c1"), answer("ok")]).await;
    let request = extract_request_id(&turn.next("tool-permission-request").await);

    let waiting = entry("sent while the dialog is open");
    assert_eq!(
        chat_state.turns.inject(turn.thread_id, waiting),
        Injection::TakenIn
    );
    assert!(
        chat_state
            .pending_tool_approvals
            .lock()
            .unwrap()
            .contains_key(&request),
        "the approval still waits"
    );
    assert!(turn
        .rows(&db)
        .iter()
        .all(|r| r.role != MessageRole::ToolCall));

    respond(&chat_state, request, ApprovalDecision::Allow);
    turn.join().await;

    let rows = turn.rows(&db);
    assert_eq!(
        roles(&rows),
        [
            MessageRole::User,
            MessageRole::ToolCall,
            MessageRole::ToolResult,
            MessageRole::User,
            MessageRole::Assistant
        ]
    );
    assert_eq!(rows[3].content, "sent while the dialog is open");
    assert_eq!(turn.injected().len(), 1);
}

#[tokio::test]
async fn the_wrap_up_step_at_the_round_cap_takes_no_message() {
    let (db, chat_state) = setup("auto");
    db.write(|tx| preferences::insert_or_update(tx, PrefScope::Vault, "chat.maxToolRounds", "1"))
        .unwrap();
    let mut turn = start(
        &db,
        &chat_state,
        vec![tool_call("c1"), answer("wrapped up")],
    )
    .await;
    chat_state
        .turns
        .inject(turn.thread_id, entry("not for the wrap-up"));

    turn.join().await;

    let rows = turn.rows(&db);
    assert_eq!(user_rows(&rows).len(), 1, "the entry was not stored");
    assert!(turn.injected().is_empty());
    let requests = turn.requests.lock().unwrap();
    let last = requests[1].messages.last().unwrap();
    assert!(
        last.content.contains("used all the tool rounds"),
        "the wrap-up instruction is the last message: {}",
        last.content
    );
    assert!(requests[1]
        .messages
        .iter()
        .all(|m| m.content != "not for the wrap-up"));
    assert_eq!(
        rows.last().unwrap().finish_reason,
        Some(FinishReason::ToolLimitReached)
    );
}

#[tokio::test]
async fn a_replay_of_a_stored_key_stores_nothing_and_reports_nothing() {
    let (db, chat_state) = setup("auto");
    let mut turn = start(&db, &chat_state, vec![tool_call("c1"), answer("ok")]).await;
    let replayed = entry("already in the history");
    let key = replayed.key;
    let thread = turn.thread_id;
    let existing = derive_message_ids(&key.to_string()).0;
    db.write(move |tx| {
        msg_store::insert_message(
            tx,
            &ChatMessage {
                id: existing,
                thread_id: thread,
                parent_id: None,
                role: MessageRole::User,
                content: "already in the history".into(),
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
    .unwrap();
    chat_state.turns.inject(turn.thread_id, replayed);

    turn.join().await;

    let rows = turn.rows(&db);
    let with_key = rows
        .iter()
        .filter(|r| r.idempotency_key.as_deref() == Some(key.to_string().as_str()))
        .count();
    assert_eq!(with_key, 1, "one row for the key, not two");
    assert!(turn.injected().is_empty());
}

#[tokio::test]
async fn a_stop_during_an_open_round_stores_no_round_rows_and_takes_no_message() {
    let (db, chat_state) = setup("manual");
    let mut turn = start(&db, &chat_state, vec![tool_call("c1"), answer("never")]).await;
    let _request = extract_request_id(&turn.next("tool-permission-request").await);
    let waiting = entry("queued while the round is open");
    chat_state.turns.inject(turn.thread_id, waiting);

    assert!(chat_state.abort_turn_by_id(turn.assistant_message_id));
    turn.join().await;

    let rows = turn.rows(&db);
    assert!(
        rows.iter()
            .all(|r| r.role != MessageRole::ToolCall && r.role != MessageRole::ToolResult),
        "an interrupted round leaves no trace"
    );
    assert_eq!(
        user_rows(&rows).len(),
        1,
        "the entry was handed back, not stored"
    );
    assert!(turn.injected().is_empty());
    assert_eq!(
        rows.last().unwrap().finish_reason,
        Some(FinishReason::Cancelled)
    );
}

#[tokio::test]
async fn a_stop_right_after_an_injection_leaves_the_row_in_the_history_and_reports_it_once() {
    let (db, chat_state) = setup("manual");
    // Two rounds: the first is answered, the second parks on its own approval after the injection.
    let mut turn = start(
        &db,
        &chat_state,
        vec![tool_call("c1"), tool_call("c2"), answer("never")],
    )
    .await;
    let first = extract_request_id(&turn.next("tool-permission-request").await);
    let injected = entry("goes in after round one");
    let key = injected.key;
    chat_state.turns.inject(turn.thread_id, injected);
    respond(&chat_state, first, ApprovalDecision::Allow);
    let _second = extract_request_id(&turn.next("tool-permission-request").await);

    assert!(chat_state.abort_turn_by_id(turn.assistant_message_id));
    turn.join().await;

    let rows = turn.rows(&db);
    let stored = rows
        .iter()
        .filter(|r| r.idempotency_key.as_deref() == Some(key.to_string().as_str()))
        .count();
    assert_eq!(stored, 1, "the row stays");
    assert_eq!(turn.injected().len(), 1, "reported once");
    assert_eq!(
        rows.last().unwrap().finish_reason,
        Some(FinishReason::Cancelled)
    );
}

/// An entry the turn took and a stop landing together: stored and reported exactly once, or given back
/// unstored, never both and never neither (FR-103). The stop lands after a different number of
/// scheduler turns each time, so the points on both sides of taking are met.
#[tokio::test]
async fn an_entry_and_a_stop_landing_together_are_stored_and_reported_both_or_neither() {
    for yields in 0..12 {
        let (db, chat_state) = setup("manual");
        let mut turn = start(&db, &chat_state, vec![tool_call("c1"), answer("ok")]).await;
        let request = extract_request_id(&turn.next("tool-permission-request").await);
        let entry = entry("races the stop");
        let key = entry.key;
        chat_state.turns.inject(turn.thread_id, entry);

        respond(&chat_state, request, ApprovalDecision::Allow);
        for _ in 0..yields {
            tokio::task::yield_now().await;
        }
        chat_state.abort_turn_by_id(turn.assistant_message_id);
        turn.join().await;

        let rows = turn.rows(&db);
        let stored = rows
            .iter()
            .filter(|r| r.idempotency_key.as_deref() == Some(key.to_string().as_str()))
            .count();
        let reported = turn.injected().len();
        assert!(stored <= 1, "yields {yields}: stored {stored} times");
        assert_eq!(
            stored,
            reported,
            "yields {yields}: stored {stored} but reported {reported}; events {:?}",
            turn.names()
        );
    }
}

#[tokio::test]
async fn an_entry_of_another_conversation_never_reaches_the_turn() {
    let (db, chat_state) = setup("auto");
    let mut turn = start(&db, &chat_state, vec![tool_call("c1"), answer("ok")]).await;

    assert_eq!(
        chat_state
            .turns
            .inject(Uuid::new_v4(), entry("someone else's")),
        Injection::NoRunningTurn
    );

    turn.join().await;
    assert!(turn.injected().is_empty());
    assert_eq!(user_rows(&turn.rows(&db)).len(), 1);
}
