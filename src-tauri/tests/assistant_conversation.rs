//! Spoken choices from the tool round to the answer (spec 066 T090, US4): a scripted model calls
//! `ask_user`, the assistant's bridge and driver ask the question aloud, and what the user says
//! reaches the waiting turn. Audio and the runtime around the driver are replaced by a fake.
#![cfg(feature = "voice")]

#[allow(dead_code)]
#[path = "common/tool_loop_fixture.rs"]
mod tool_loop_fixture;
use tool_loop_fixture::*;

use std::sync::Arc;
use std::time::{Duration, Instant};

use haex_lib::adapters::types::{ToolCall as LlmToolCall, ToolSpec};
use haex_lib::adapters::StreamChunk;
use haex_lib::assistant::approval::ToolFacts;
use haex_lib::assistant::conversation::Timing;
use haex_lib::assistant::driver::{Core, Input, Note, Ports, StateWire};
use haex_lib::assistant::speakable::{Civil, Clock};
use haex_lib::assistant::tones::ToneId;
use haex_lib::assistant::turn::Bridge;
use haex_lib::chat::choices::ChoiceAnswer;
use haex_lib::chat::session::ChatState;
use haex_lib::chat::tools::ask_user::AskUserTool;
use haex_lib::storage::chat_messages::{self as msg_store, MessageRole};
use haex_lib::storage::query;
use haex_lib::storage::voice_transcript::Outcome;
use serde_json::{json, Value};
use uuid::Uuid;

/// The driver's world: answers go to the real chat state, everything else is only noted.
struct Room {
    chat: Arc<ChatState>,
    listener: u64,
    spoken: Vec<String>,
}

impl Ports for Room {
    fn tone(&mut self, _tone: ToneId) -> Duration {
        Duration::ZERO
    }
    fn listen(&mut self, id: u64) {
        self.listener = id;
    }
    fn stop_listening(&mut self) {}
    fn start_turn(&mut self, _: u64, _: Option<Uuid>, _: String, _: bool) {}
    fn decide(&mut self, id: &str, _allow: bool) {
        panic!("no approval is open, but {id} was decided");
    }
    fn answer_choice(&mut self, id: &str, answer: ChoiceAnswer) {
        let id = Uuid::parse_str(id).expect("the id of the request");
        let waited = self.chat.pending_choices.resolve(id, answer);
        assert!(waited.expect("an open question"), "the round still waits");
    }
    fn settle_question(&mut self, _id: String, _outcome: Outcome) {}
    fn abort_turn(&mut self) {}
    fn say(&mut self, text: String) -> u64 {
        self.spoken.push(text);
        self.spoken.len() as u64
    }
    fn stop_output(&mut self) {}
    fn stop_ticket(&mut self, _ticket: u64) {}
    fn publish(&mut self, _state: &StateWire) {}
    fn close_audio(&mut self) {}
    fn record(&mut self, _thread_id: Uuid, _note: Note) {}
}

/// Lets the model ask `question` with `options` and the user say `answer`. Returns what haex said
/// and the stored tool calls and results, as (role, content).
async fn converse(
    question: &str,
    options: &[&str],
    answer: &str,
) -> (Vec<String>, Vec<(MessageRole, String)>) {
    let db = open_db();
    let (thread_id, user_message_id) = (Uuid::new_v4(), Uuid::new_v4());
    seed_thread(&db, thread_id, user_message_id);
    set_permission_mode(&db, "auto");
    let chat = Arc::new(ChatState::new());
    chat.tool_registry
        .lock()
        .unwrap()
        .register(Arc::new(AskUserTool));
    let adapter = StubAdapter::new(vec![
        vec![Ok(StreamChunk::ToolCalls(vec![LlmToolCall {
            id: "call-1".to_owned(),
            name: "ask_user".to_owned(),
            input: json!({ "question": question, "options": options }),
        }]))],
        vec![Ok(StreamChunk::Done {
            finish_reason: Some("end_turn".to_owned()),
            prompt_tokens: Some(1),
            completion_tokens: Some(1),
            ttft_ms: Some(1),
            total_ms: 1,
        })],
    ]);
    let session = session_with(adapter).await;
    let mut request = base_request();
    request.tools.push(ToolSpec {
        name: "ask_user".to_owned(),
        description: String::new(),
        input_schema: json!({ "type": "object" }),
    });
    let stream = session.adapter.stream_chat(request.clone()).await.unwrap();

    let now = Instant::now();
    let mut core = Core::new("de", Timing::default(), now);
    let mut room = Room {
        chat: Arc::clone(&chat),
        listener: 0,
        spoken: Vec::new(),
    };
    core.on(Input::SwitchOn, now, &mut room);
    let text = "Schick die Präsentation an das Team".to_owned();
    let listener = room.listener;
    core.on(Input::Heard { listener, text }, now, &mut room);

    let clock = Clock {
        now: Civil::new(2026, 12, 23, 10, 0),
        utc_offset_minutes: 60,
    };
    let mut bridge = Bridge::new("de", clock, false, Box::new(|_| ToolFacts::default()));
    let (handle, mut events) = spawn_turn(
        db.clone(),
        chat,
        session,
        thread_id,
        user_message_id,
        Uuid::new_v4(),
        request,
        stream,
    );
    while let Some((name, payload)) = events.recv().await {
        for output in bridge.on_event(&name, &payload) {
            core.on(Input::Turn { round: 1, output }, now, &mut room);
        }
        if name == "chat-choice-request" {
            let said = room.spoken.len() as u64;
            core.on(Input::Played(said), now, &mut room);
            let (listener, text) = (room.listener, answer.to_owned());
            core.on(Input::Heard { listener, text }, now, &mut room);
        }
    }
    handle.await.unwrap();
    let rows = query::read(&db, |r| msg_store::list_messages(r, thread_id)).unwrap();
    let tools = rows
        .into_iter()
        .filter(|m| matches!(m.role, MessageRole::ToolCall | MessageRole::ToolResult))
        .map(|m| (m.role, m.content))
        .collect();
    (room.spoken, tools)
}

/// The one result of the one tool call.
fn only_result(rows: &[(MessageRole, String)]) -> &str {
    match rows {
        [(MessageRole::ToolCall, _), (MessageRole::ToolResult, content)] => content,
        other => panic!("expected one call and its result, got {other:?}"),
    }
}

#[tokio::test]
async fn the_second_one_picks_the_second_option() {
    let (spoken, rows) = converse("Welche meinst du?", &["Quartal", "Roadmap"], "Die zweite").await;
    assert_eq!(
        spoken,
        ["Welche meinst du? Erstens: Quartal. Zweitens: Roadmap."]
    );
    let result: Value = serde_json::from_str(only_result(&rows)).unwrap();
    assert_eq!(result, json!({ "answer": "Roadmap" }));
}

#[tokio::test]
async fn a_declined_suggestion_leads_to_no_further_tool_call() {
    let (_, rows) = converse(
        "Soll ich für Freitag eine Erinnerung anlegen?",
        &["Um 9 Uhr", "Um 14 Uhr"],
        "Nein, danke.",
    )
    .await;
    assert_eq!(only_result(&rows), "declined_by_user");
}
