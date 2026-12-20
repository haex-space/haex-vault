//! End-to-end coverage of a loaded model requesting and processing a command.

use super::*;

/// CI-stable E2E coverage for the complete vault → loaded-model-session →
/// real host CLI → follow-up response path. The adapter is scripted so CI
/// tests the command/tool-loop wiring without depending on sampling behavior
/// or a network-hosted model artifact; the ignored test below covers the
/// additional real-GGUF boundary.
#[tokio::test]
async fn ci_e2e_loaded_model_can_request_and_process_a_cli_command() {
    let db = open_db();
    let thread_id = Uuid::new_v4();
    let user_message_id = Uuid::new_v4();
    let assistant_message_id = Uuid::new_v4();
    seed_thread(&db, thread_id, user_message_id);
    set_permission_mode(&db, "manual");

    let marker = "HAEX_CI_E2E_CLI_OK";
    #[cfg(not(windows))]
    let expected_command = format!("printf {marker}");
    #[cfg(windows)]
    let expected_command = format!("echo {marker}");

    let adapter = StubAdapter::new(vec![
        vec![Ok(StreamChunk::ToolCalls(vec![LlmToolCall {
            id: "ci-cli-call".to_string(),
            name: "run_command".to_string(),
            input: serde_json::json!({"command": expected_command.clone()}),
        }]))],
        vec![
            Ok(StreamChunk::Delta {
                content: format!("CLI output: {marker}"),
                reasoning: None,
            }),
            Ok(StreamChunk::Done {
                finish_reason: Some("end_turn".to_string()),
                prompt_tokens: Some(1),
                completion_tokens: Some(4),
                ttft_ms: Some(1),
                total_ms: 1,
            }),
        ],
    ]);
    let session = session_with(adapter).await;
    assert_eq!(session.model_id, "stub-model");

    let request = ChatRequest {
        sampling: Default::default(),
        model_id: session.model_id.clone(),
        thread_id: None,
        system_prompt: Some("Use run_command exactly once.".to_string()),
        messages: Vec::new(),
        reasoning_requested: false,
        max_new_tokens: Some(16),
        tools: vec![ToolSpec {
            name: "run_command".to_string(),
            description: "Runs a shell command and returns its output.".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {"command": {"type": "string"}},
                "required": ["command"]
            }),
        }],
        autonomy_mode: Default::default(),
        autonomy_deny: Default::default(),
        reasoning_option: Default::default(),
        capabilities: Default::default(),
    };
    let stream = session
        .adapter
        .stream_chat(request.clone())
        .await
        .expect("the loaded test model must start streaming");
    let chat_state = Arc::new(ChatState::new());
    let (handle, mut events) = spawn_turn(
        db.clone(),
        chat_state.clone(),
        session,
        thread_id,
        user_message_id,
        assistant_message_id,
        request,
        stream,
    );

    let mut permission_request_seen = false;
    while let Some((event_name, payload)) = events.recv().await {
        if event_name != "tool-permission-request" {
            continue;
        }
        assert!(
            !permission_request_seen,
            "the model requested more than one command"
        );
        permission_request_seen = true;
        assert_eq!(payload["toolName"], "run_command");
        assert_eq!(payload["riskClass"], "risky");
        assert_eq!(
            payload["toolInput"]["command"], expected_command,
            "the fixture must approve only the expected harmless command"
        );
        respond(
            &chat_state,
            extract_request_id(&payload),
            ApprovalDecision::Allow,
        );
    }
    handle.await.expect("the CI E2E turn task must not panic");
    assert!(permission_request_seen);

    let rows = query::read(&db, |r| msg_store::list_messages(r, thread_id))
        .expect("the encrypted vault must contain the completed turn");
    let tool_call = rows
        .iter()
        .find(|message| message.role == MessageRole::ToolCall)
        .expect("the CLI call must be persisted");
    assert_eq!(tool_call.tool_source.as_deref(), Some("cli"));

    let tool_result = rows
        .iter()
        .find(|message| message.role == MessageRole::ToolResult)
        .expect("the CLI result must be persisted");
    assert_eq!(tool_result.tool_source, None);
    assert_eq!(tool_result.tool_is_error, Some(false));
    assert!(tool_result.content.contains(marker));

    let assistant = rows
        .iter()
        .find(|message| message.id == assistant_message_id)
        .expect("the final model response must be persisted");
    assert_eq!(assistant.finish_reason, Some(FinishReason::Complete));
    assert!(assistant.content.contains(marker));
}

/// Real-model acceptance coverage for the complete local tool path. This is
/// intentionally ignored in ordinary test runs: it loads a GGUF and may
/// download the tokenizer on first use. The command is approved only after the
/// test has verified the exact harmless fixture command proposed by the model.
#[cfg(feature = "llm-llamacpp")]
#[tokio::test]
#[ignore = "requires HAEX_TEST_GGUF pointing at a tool-capable GGUF"]
async fn a_real_local_model_can_request_and_process_a_cli_command() {
    let configured_model_path =
        env::var("HAEX_TEST_GGUF").expect("HAEX_TEST_GGUF must point at a tool-capable GGUF file");
    let model_path = if let Some(rest) = configured_model_path.strip_prefix("~/") {
        env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(rest))
            .unwrap_or_else(|| PathBuf::from(configured_model_path))
    } else {
        PathBuf::from(configured_model_path)
    };
    let model = LlamaCppAdapter::load(
        &model_path,
        LoadOptions {
            context_window: None,
            gpu_layers: None,
            threads: None,
            drafter: None,
            ..LoadOptions::default()
        },
    )
    .await
    .expect("real local model must load");

    let marker = "HAEX_REAL_LLM_CLI_OK";
    #[cfg(not(windows))]
    let expected_command = format!("printf {marker}");
    #[cfg(windows)]
    let expected_command = format!("echo {marker}");

    let db = open_db();
    let thread_id = Uuid::new_v4();
    let user_message_id = Uuid::new_v4();
    let assistant_message_id = Uuid::new_v4();
    seed_thread(&db, thread_id, user_message_id);
    set_permission_mode(&db, "manual");

    let chat_state = Arc::new(ChatState::new());
    let session = ActiveSession {
        model_id: "real-local-test-model".to_string(),
        provider_id: None,
        provider_kind: ProviderKind::Local,
        adapter: Arc::new(model),
        tokenizer_repo: "Qwen/Qwen3-4B".to_string(),
        context_window: None,
        engine: None,
    };
    let request = ChatRequest {
        sampling: Default::default(),
        model_id: String::new(),
        thread_id: None,
        system_prompt: Some("You are an agent with a run_command tool. Use the tool when the user asks you to run a command. After the tool result, answer with the command output and nothing else.".to_string()),
        messages: vec![LlmMessage {
            role: ChatRole::User,
            attachments: Vec::new(),
            content: format!("Use run_command to execute exactly this harmless command: {expected_command}"),
        }],
        reasoning_requested: false,
        max_new_tokens: Some(256),
        tools: vec![ToolSpec {
            name: "run_command".to_string(),
            description: "Runs a shell command on the user's device and returns its output."
                .to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string" }
                },
                "required": ["command"]
            }),
        }],
        autonomy_mode: Default::default(),
        autonomy_deny: Default::default(),
        reasoning_option: Default::default(),
        capabilities: Default::default(),
    };
    let stream = session
        .adapter
        .stream_chat(request.clone())
        .await
        .expect("real local model must start streaming");

    let (handle, mut events) = spawn_turn(
        db.clone(),
        chat_state.clone(),
        session,
        thread_id,
        user_message_id,
        assistant_message_id,
        request,
        stream,
    );

    let mut approved_one_expected_command = false;
    let mut generated_text = String::new();
    let mut observed_events = Vec::new();
    let mut observed_errors = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(600), async {
        while let Some((event_name, payload)) = events.recv().await {
            observed_events.push(event_name.clone());
            if event_name == "chat-message-error" {
                observed_errors.push(payload.clone());
            }
            if event_name == "chat-token" {
                if let Some(delta) = payload["delta"].as_str() {
                    generated_text.push_str(delta);
                }
            }
            if event_name != "tool-permission-request" {
                if event_name == "chat-turn-complete" {
                    break;
                }
                continue;
            }

            assert!(
                !approved_one_expected_command,
                "the model requested more than one command"
            );
            assert_eq!(payload["toolName"], "run_command");
            assert_eq!(payload["riskClass"], "risky");
            let request_id = extract_request_id(&payload);
            let command = payload["toolInput"]["command"]
                .as_str()
                .expect("run_command input must contain a command string");
            assert_eq!(
                command, expected_command,
                "refusing to approve an unexpected model-generated command"
            );
            respond(&chat_state, request_id, ApprovalDecision::Allow);
            approved_one_expected_command = true;
        }
    })
    .await
    .expect("real local tool turn must finish within ten minutes");

    handle
        .await
        .expect("real local tool turn task must not panic");
    assert!(
        approved_one_expected_command,
        "the local model did not request run_command; events={observed_events:?}; errors={observed_errors:?}; generated={generated_text:?}"
    );

    let rows = query::read(&db, |r| msg_store::list_messages(r, thread_id)).unwrap();
    let tool_call = rows
        .iter()
        .find(|message| message.role == MessageRole::ToolCall)
        .expect("the approved CLI call must be persisted");
    assert_eq!(tool_call.tool_name.as_deref(), Some("run_command"));
    assert_eq!(tool_call.tool_source.as_deref(), Some("cli"));
    assert_eq!(
        serde_json::from_str::<Value>(tool_call.tool_input.as_deref().unwrap()).unwrap()["command"],
        expected_command
    );

    let tool_result = rows
        .iter()
        .find(|message| message.role == MessageRole::ToolResult)
        .expect("the CLI result must be persisted");
    assert_eq!(tool_result.tool_is_error, Some(false));
    assert!(tool_result.content.contains(marker));

    let assistant = rows
        .iter()
        .find(|message| message.id == assistant_message_id)
        .expect("the model's post-tool answer must be persisted");
    assert_eq!(assistant.finish_reason, Some(FinishReason::Complete));
    assert!(
        assistant.content.contains(marker),
        "the model must process the CLI output in its final answer: {:?}",
        assistant.content
    );
}
