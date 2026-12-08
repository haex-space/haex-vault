//! Injected messages around approvals, the round cap, replays, stops and other conversations.

use super::*;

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
