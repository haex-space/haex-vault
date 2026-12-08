//! Unanswered requests, plan mode, concurrent requests and mode changes while a request is pending.

use super::*;

#[tokio::test]
async fn an_unanswered_request_leaves_the_turn_waiting_indefinitely() {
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

    let adapter = StubAdapter::new(vec![vec![Ok(StreamChunk::ToolCalls(vec![LlmToolCall {
        id: "call-1".to_string(),
        name: "echo".to_string(),
        input: serde_json::json!({}),
    }]))]]);
    let session = session_with(adapter).await;
    let request = base_request();
    let stream = session.adapter.stream_chat(request.clone()).await.unwrap();

    let (mut handle, mut rx) = spawn_turn(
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

    // Never respond — the turn must still be running after a bounded
    // wait, not auto-decided one way or the other (spec.md Acceptance
    // Scenario 5).
    let outcome = tokio::time::timeout(std::time::Duration::from_millis(200), &mut handle).await;
    assert!(
        outcome.is_err(),
        "an unanswered request must not be auto-decided"
    );
    handle.abort();
}

#[tokio::test]
async fn plan_mode_blocks_a_risky_tool_without_any_prompt() {
    let db = open_db();
    let thread_id = Uuid::new_v4();
    let user_message_id = Uuid::new_v4();
    let assistant_message_id = Uuid::new_v4();
    seed_thread(&db, thread_id, user_message_id);
    set_permission_mode(&db, "plan");

    // `ChatState::new()` registers the host-CLI tool, always `Risky`.
    let chat_state = ChatState::new();

    let adapter = StubAdapter::new(vec![
        vec![Ok(StreamChunk::ToolCalls(vec![LlmToolCall {
            id: "call-1".to_string(),
            name: "run_command".to_string(),
            input: serde_json::json!({ "command": "echo hi" }),
        }]))],
        vec![Ok(StreamChunk::Done {
            finish_reason: Some("end_turn".to_string()),
            prompt_tokens: Some(1),
            completion_tokens: Some(1),
            ttft_ms: Some(1),
            total_ms: 1,
        })],
    ]);
    let session = session_with(adapter).await;

    let (rows, events) = run_scripted_turn(
        &db,
        &chat_state,
        &session,
        thread_id,
        user_message_id,
        assistant_message_id,
    )
    .await;

    assert!(
        !events.iter().any(|(n, _)| n == "tool-permission-request"),
        "plan mode must never prompt for a blocked risky action"
    );
    let tool_result = rows
        .iter()
        .find(|m| m.role == MessageRole::ToolResult)
        .expect("tool_result row");
    assert_eq!(tool_result.tool_is_error, Some(true));
    assert_eq!(tool_result.content, "blocked_by_plan_mode");
    let final_row = rows
        .iter()
        .find(|m| m.id == assistant_message_id)
        .expect("terminal assistant row");
    assert_eq!(final_row.finish_reason, Some(FinishReason::Complete));
}

#[tokio::test]
async fn two_independent_risky_calls_each_get_their_own_pending_request() {
    let db = open_db();
    let thread_id = Uuid::new_v4();
    let user_message_id = Uuid::new_v4();
    let assistant_message_id = Uuid::new_v4();
    seed_thread(&db, thread_id, user_message_id);
    set_permission_mode(&db, "manual");

    let chat_state = Arc::new(ChatState::new());
    {
        let mut registry = chat_state.tool_registry.lock().unwrap();
        registry.register(Arc::new(ScriptedTool {
            name: "tool_a",
            risk_class: RiskClass::Risky,
            fails: false,
        }));
        registry.register(Arc::new(ScriptedTool {
            name: "tool_b",
            risk_class: RiskClass::Risky,
            fails: false,
        }));
    }

    let adapter = StubAdapter::new(vec![
        vec![Ok(StreamChunk::ToolCalls(vec![
            LlmToolCall {
                id: "call-a".to_string(),
                name: "tool_a".to_string(),
                input: serde_json::json!({}),
            },
            LlmToolCall {
                id: "call-b".to_string(),
                name: "tool_b".to_string(),
                input: serde_json::json!({}),
            },
        ]))],
        vec![Ok(StreamChunk::Done {
            finish_reason: Some("end_turn".to_string()),
            prompt_tokens: Some(1),
            completion_tokens: Some(1),
            ttft_ms: Some(1),
            total_ms: 1,
        })],
    ]);
    let session = session_with(adapter).await;
    let request = base_request();
    let stream = session.adapter.stream_chat(request.clone()).await.unwrap();

    let (mut handle, mut rx) = spawn_turn(
        db.clone(),
        chat_state.clone(),
        session,
        thread_id,
        user_message_id,
        assistant_message_id,
        request,
        stream,
    );

    let (name1, payload1) = rx.recv().await.expect("first request");
    assert_eq!(name1, "tool-permission-request");
    let (name2, payload2) = rx.recv().await.expect("second request");
    assert_eq!(name2, "tool-permission-request");

    let id1 = extract_request_id(&payload1);
    let id2 = extract_request_id(&payload2);
    assert_ne!(id1, id2, "each call must mint its own request id");

    respond(&chat_state, id1, ApprovalDecision::Allow);
    let outcome = tokio::time::timeout(std::time::Duration::from_millis(150), &mut handle).await;
    assert!(
        outcome.is_err(),
        "approving one request must not resolve or affect the other"
    );

    respond(&chat_state, id2, ApprovalDecision::Deny);
    handle.await.unwrap();

    let rows = query::read(&db, |r| msg_store::list_messages(r, thread_id)).unwrap();
    let result_a = rows
        .iter()
        .find(|m| m.role == MessageRole::ToolResult && m.tool_call_id.as_deref() == Some("call-a"))
        .expect("result for call-a");
    let result_b = rows
        .iter()
        .find(|m| m.role == MessageRole::ToolResult && m.tool_call_id.as_deref() == Some("call-b"))
        .expect("result for call-b");
    assert_eq!(result_a.tool_is_error, Some(false));
    assert_eq!(result_b.tool_is_error, Some(true));
}

#[tokio::test]
async fn a_mode_change_while_pending_only_affects_the_next_tool_use() {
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

    // Round 1 (Manual -> Ask) then round 2 (mode flips to Auto in
    // between -> must not ask again for the same Safe tool).
    let adapter = StubAdapter::new(vec![
        vec![Ok(StreamChunk::ToolCalls(vec![LlmToolCall {
            id: "call-1".to_string(),
            name: "echo".to_string(),
            input: serde_json::json!({}),
        }]))],
        vec![Ok(StreamChunk::ToolCalls(vec![LlmToolCall {
            id: "call-2".to_string(),
            name: "echo".to_string(),
            input: serde_json::json!({}),
        }]))],
        vec![Ok(StreamChunk::Done {
            finish_reason: Some("end_turn".to_string()),
            prompt_tokens: Some(1),
            completion_tokens: Some(1),
            ttft_ms: Some(1),
            total_ms: 1,
        })],
    ]);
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

    let (name1, payload1) = rx.recv().await.expect("round 1's request");
    assert_eq!(name1, "tool-permission-request");
    let id1 = extract_request_id(&payload1);

    // Flip the mode while round 1's request is still pending.
    set_permission_mode(&db, "auto");
    respond(&chat_state, id1, ApprovalDecision::Allow);

    handle.await.unwrap();
    rx.close();
    let mut further_requests = 0;
    while let Ok((name, _)) = rx.try_recv() {
        if name == "tool-permission-request" {
            further_requests += 1;
        }
    }
    assert_eq!(
        further_requests, 0,
        "round 2 must observe the new mode and execute without asking"
    );

    let rows = query::read(&db, |r| msg_store::list_messages(r, thread_id)).unwrap();
    let tool_call_rows = rows
        .iter()
        .filter(|m| m.role == MessageRole::ToolCall)
        .count();
    assert_eq!(tool_call_rows, 2, "both rounds must have executed");
}
