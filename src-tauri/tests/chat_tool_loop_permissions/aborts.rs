//! Aborting a turn while a tool runs or while a permission request is pending.

use super::*;

/// T030 (US3): aborting while the host-CLI tool is actually executing (as
/// opposed to waiting on approval) kills the OS process and ends the turn
/// as `Cancelled`, with no rows persisted for the interrupted round. Only
/// one step is scripted — if the loop incorrectly proceeded to a further
/// step after cancellation (T033), `StubAdapter` would panic on running out
/// of scripted steps, and `handle.await.unwrap()` below would fail.
#[tokio::test]
async fn aborting_during_tool_execution_kills_the_process_and_ends_the_turn() {
    let db = open_db();
    let thread_id = Uuid::new_v4();
    let user_message_id = Uuid::new_v4();
    let assistant_message_id = Uuid::new_v4();
    seed_thread(&db, thread_id, user_message_id);
    // `auto` still asks for a `Risky` call (the CLI tool is always Risky,
    // spec.md FR-015) — this only avoids a second, irrelevant prompt for
    // the mode switcher itself; `manual` would behave identically here.
    set_permission_mode(&db, "auto");

    let chat_state = Arc::new(ChatState::new());

    let adapter = StubAdapter::new(vec![vec![Ok(StreamChunk::ToolCalls(vec![LlmToolCall {
        id: "call-1".to_string(),
        name: "run_command".to_string(),
        input: serde_json::json!({ "command": "sleep 5" }),
    }]))]]);
    let session = session_with(adapter).await;
    let request = base_request();
    let stream = session.adapter.stream_chat(request.clone()).await.unwrap();

    let (handle, mut rx) = spawn_turn(
        db.clone(),
        chat_state.clone(),
        session,
        thread_id,
        user_message_id,
        assistant_message_id,
        request,
        stream,
    );

    let (name, payload) = rx.recv().await.expect("an event must arrive");
    assert_eq!(name, "tool-permission-request");
    respond(
        &chat_state,
        extract_request_id(&payload),
        ApprovalDecision::Allow,
    );

    // Give the approved call a moment to actually spawn `sleep 5` before
    // aborting, so this exercises "kill a running process", not "cancel
    // before it ever started".
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let started = std::time::Instant::now();
    abort_turn(&chat_state).unwrap();

    handle.await.unwrap();
    let elapsed = started.elapsed();
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "abort must kill the sleeping process rather than waiting it out: took {elapsed:?}"
    );

    let rows = query::read(&db, |r| msg_store::list_messages(r, thread_id)).unwrap();
    assert!(
        rows.iter()
            .all(|m| m.role != MessageRole::ToolCall && m.role != MessageRole::ToolResult),
        "an interrupted round must leave no tool_call/tool_result rows"
    );
    let final_row = rows
        .iter()
        .find(|m| m.id == assistant_message_id)
        .expect("terminal assistant row");
    assert_eq!(final_row.finish_reason, Some(FinishReason::Cancelled));
    assert!(
        !events_after(&mut rx)
            .iter()
            .any(|(n, _)| n == "chat-tool-call" || n == "chat-tool-result"),
        "no tool-call/tool-result event for an interrupted round"
    );
}

/// T031 (US3): aborting while a `tool-permission-request` is still pending
/// (never approved or denied) resolves the wait as cancelled, distinct
/// from a user `Deny` — no `tool_result` row with a denial reason, and the
/// turn ends as `Cancelled` rather than continuing (spec.md Acceptance
/// Scenario, US3).
#[tokio::test]
async fn aborting_a_pending_permission_request_cancels_the_turn_not_denies_it() {
    let db = open_db();
    let thread_id = Uuid::new_v4();
    let user_message_id = Uuid::new_v4();
    let assistant_message_id = Uuid::new_v4();
    seed_thread(&db, thread_id, user_message_id);
    set_permission_mode(&db, "manual");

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

    // Only one step scripted — see the T030 test above for why that also
    // covers T033 (no further step after cancellation).
    let adapter = StubAdapter::new(vec![vec![Ok(StreamChunk::ToolCalls(vec![LlmToolCall {
        id: "call-1".to_string(),
        name: "echo".to_string(),
        input: serde_json::json!({}),
    }]))]]);
    let session = session_with(adapter).await;
    let request = base_request();
    let stream = session.adapter.stream_chat(request.clone()).await.unwrap();

    let (handle, mut rx) = spawn_turn(
        db.clone(),
        chat_state.clone(),
        session,
        thread_id,
        user_message_id,
        assistant_message_id,
        request,
        stream,
    );

    let (name, _payload) = rx.recv().await.expect("an event must arrive");
    assert_eq!(name, "tool-permission-request");

    // Never respond — abort instead.
    abort_turn(&chat_state).unwrap();
    handle.await.unwrap();

    let rows = query::read(&db, |r| msg_store::list_messages(r, thread_id)).unwrap();
    assert!(
        rows.iter()
            .all(|m| m.role != MessageRole::ToolCall && m.role != MessageRole::ToolResult),
        "an interrupted round must leave no tool_call/tool_result rows — no denial row either"
    );
    let final_row = rows
        .iter()
        .find(|m| m.id == assistant_message_id)
        .expect("terminal assistant row");
    assert_eq!(final_row.finish_reason, Some(FinishReason::Cancelled));
}
