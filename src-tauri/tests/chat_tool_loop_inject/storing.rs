//! How a message sent into a running turn is stored, ordered, chained and read.

use super::*;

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
