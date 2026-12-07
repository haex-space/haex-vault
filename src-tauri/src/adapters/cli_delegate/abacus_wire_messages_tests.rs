//! Parsing and writing the stream-json messages of the Abacus program: events, tool requests, results, answers and fatal reasons.

use super::*;

#[tokio::test]
async fn attachment_names_cannot_escape_the_run_folder() {
    let temp = TempDir::new().unwrap();
    let run = RunFolder::create(&temp.path().join("run"), &temp.path().join("home")).unwrap();
    let mut req = request(DelegateVendor::Abacus.as_str());
    req.messages[0].attachments.push(Attachment {
        name: "../../outside.txt".to_string(),
        kind: AttachmentKind::Text,
        media_type: "text/plain".to_string(),
        bytes: b"inside the run folder".to_vec(),
    });

    write_attachments(&req, &run).await.unwrap();

    assert_eq!(
        fs::read(run.path().join("attachment-0-.._.._outside.txt")).unwrap(),
        b"inside the run folder"
    );
    assert!(!temp.path().join("outside.txt").exists());
}

// ---- the pure parts ----

#[test]
fn text_events_become_text_and_unknown_events_are_ignored() {
    let line = r#"{"type":"event","event":{"type":"text_delta","content":"Hel"},"session_id":null,"uuid":"u"}"#;
    assert_eq!(parse_line(line), Line::Text("Hel".into()));
    for other in [
        r#"{"type":"event","event":{"type":"credits","creditsUsed":1}}"#,
        r#"{"type":"event","event":{"type":"conversation_info","title":"x"}}"#,
        r#"{"type":"system","subtype":"skills_loaded"}"#,
        r#"{"type":"brand_new_message_type"}"#,
        "not json at all",
        "",
    ] {
        assert_eq!(parse_line(other), Line::Other, "{other}");
    }
    // A sub-task's text is not the answer.
    let nested = r#"{"type":"event","event":{"type":"text_delta","content":"x","subtaskId":"s1"}}"#;
    assert_eq!(parse_line(nested), Line::Other);
}

#[test]
fn the_init_message_reports_the_mode() {
    let line =
        r#"{"type":"system","subtype":"init","permission_mode":"DEFAULT","protocol_version":1}"#;
    assert_eq!(
        parse_line(line),
        Line::Init {
            permission_mode: Some("DEFAULT".into())
        }
    );
}

#[test]
fn a_tool_request_carries_its_id_name_and_input() {
    let line = r#"{"type":"control_request","request_id":"perm-1","request":{"subtype":"can_use_tool","tool_call_id":"t1","request":{"tool_name":"Bash","tool_input":{"command":"ls"}}}}"#;
    assert_eq!(
        parse_line(line),
        Line::Approval {
            request_id: "perm-1".into(),
            tool_name: "Bash".into(),
            input: json!({"command": "ls"}),
        }
    );
}

#[test]
fn a_tool_request_as_the_program_sends_it_names_the_tool_and_its_arguments() {
    // The shape measured against version 2.10.23 (research §12).
    let line = r#"{"type":"control_request","request_id":"perm-4","request":{"subtype":"can_use_tool","tool_call_id":"t4","always_allow_rules":[],"request":{"type":"generic","tool":{"id":"t4","name":"read","args":{"path":"/etc/hostname"},"status":"executing","endpoint":"file_read"},"displayName":"Read"}}}"#;
    assert_eq!(
        parse_line(line),
        Line::Approval {
            request_id: "perm-4".into(),
            tool_name: "read".into(),
            input: json!({"path": "/etc/hostname"}),
        }
    );
}

#[test]
fn a_request_for_a_haex_vault_tool_is_left_to_haex_vaults_own_check() {
    // HaexVault's server checks its tools against the agent profile and the chat's approval mode
    // itself, as with Claude Code's `--allowedTools mcp__haex`: the program must not ask again.
    assert_eq!(
        parse_line(&mcp_request("haex", "mcp_call")),
        Line::HaexTool {
            request_id: "perm-5".into()
        }
    );
}

#[test]
fn a_request_for_another_servers_tool_or_a_built_in_tool_still_asks() {
    assert!(matches!(
        parse_line(&mcp_request("other", "mcp_call")),
        Line::Approval { .. }
    ));
    // Only an MCP call counts: a built-in tool with an argument of the same name is asked about.
    assert!(matches!(
        parse_line(&mcp_request("haex", "bash")),
        Line::Approval { .. }
    ));
}

#[test]
fn a_tool_request_with_unknown_fields_still_asks_and_never_allows_on_its_own() {
    let line = r#"{"type":"control_request","request_id":"perm-2","request":{"subtype":"can_use_tool","tool_call_id":"t2","request":{"something":"else"}}}"#;
    match parse_line(line) {
        Line::Approval {
            request_id,
            tool_name,
            input,
        } => {
            assert_eq!(request_id, "perm-2");
            assert_eq!(tool_name, "Abacus tool");
            assert_eq!(input, json!({"something": "else"}));
        }
        other => panic!("{other:?}"),
    }
    // Not even an object: still a request, with the raw value.
    let bare = r#"{"type":"control_request","request_id":"perm-3","request":{"subtype":"can_use_tool","request":"text"}}"#;
    assert!(matches!(parse_line(bare), Line::Approval { .. }));
}

#[test]
fn other_control_requests_are_told_apart_and_one_without_an_id_is_ignored() {
    let line =
        r#"{"type":"control_request","request_id":"x","request":{"subtype":"something_new"}}"#;
    assert_eq!(
        parse_line(line),
        Line::UnknownRequest {
            request_id: "x".into()
        }
    );
    let no_id = r#"{"type":"control_request","request":{"subtype":"can_use_tool"}}"#;
    assert_eq!(parse_line(no_id), Line::Other);
}

#[test]
fn a_successful_result_has_its_text_and_token_counts() {
    let line = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello","token_usage":{"inputTokens":12,"outputTokens":34,"totalTokens":46},"errors":[]}"#;
    assert_eq!(
        parse_line(line),
        Line::Result {
            success: true,
            text: "Hello".into(),
            message: "Hello".into(),
            prompt_tokens: Some(12),
            completion_tokens: Some(34),
        }
    );
}

#[test]
fn a_failed_result_carries_the_first_error() {
    let line = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"x","errors":["the model refused","other"]}"#;
    match parse_line(line) {
        Line::Result {
            success, message, ..
        } => {
            assert!(!success);
            assert_eq!(message, "the model refused");
        }
        other => panic!("{other:?}"),
    }
    // An error subtype is never a success, whatever `is_error` says.
    let odd = r#"{"type":"result","subtype":"prompt_blocked","is_error":false,"result":"blocked"}"#;
    assert!(matches!(
        parse_line(odd),
        Line::Result { success: false, .. }
    ));
}

#[test]
fn the_answers_to_a_request_are_accept_or_reject_and_nothing_persistent() {
    let accepted = approval_answer("perm-1", true);
    assert_eq!(accepted["type"], "control_response");
    assert_eq!(accepted["response"]["subtype"], "success");
    assert_eq!(accepted["response"]["request_id"], "perm-1");
    assert_eq!(accepted["response"]["response"]["decision"], "accept");
    let rejected = approval_answer("perm-1", false);
    assert_eq!(rejected["response"]["response"]["decision"], "reject");
    for answer in [accepted, rejected] {
        let text = answer.to_string();
        for persistent in [
            "allowAlways",
            "allowYolo",
            "allow_always_with_rules",
            "question_answers",
        ] {
            assert!(!text.contains(persistent), "{text}");
        }
    }
}

#[test]
fn the_user_line_has_the_documented_shape() {
    assert_eq!(
        user_line("hi"),
        json!({"type": "user", "message": {"role": "user", "content": "hi"}})
    );
}

#[test]
fn a_fatal_reason_is_read_from_the_last_line_of_stderr() {
    let stderr = "some diagnostics\n{\"type\":\"fatal\",\"reason\":\"not_authenticated\"}\n";
    assert_eq!(fatal_reason(stderr).as_deref(), Some("not_authenticated"));
    assert_eq!(fatal_reason("nothing structured"), None);
    assert_eq!(
        fatal_reason("{\"type\":\"fatal\",\"reason\":\"user@example.com\"}"),
        None,
        "unknown vendor text is never returned as an error reason"
    );
}

#[test]
fn a_program_that_ends_at_once_is_classified_from_its_fatal_reason() {
    let fatal = |reason: &str| format!("{{\"type\":\"fatal\",\"reason\":\"{reason}\"}}\n");
    for reason in ["not_authenticated", "access_denied"] {
        match startup_error(fatal(reason).as_bytes()) {
            AdapterError::Unavailable { reason } => assert_eq!(reason, CREDENTIAL_REFUSED),
            other => panic!("{other:?}"),
        }
    }
    match startup_error(fatal("network_unreachable").as_bytes()) {
        AdapterError::Http { reason } => assert!(reason.contains("cannot be reached"), "{reason}"),
        other => panic!("{other:?}"),
    }
    match startup_error(fatal("no_models").as_bytes()) {
        AdapterError::Http { reason } => assert_eq!(reason, "abacusai: no_models"),
        other => panic!("{other:?}"),
    }
    // Text of the program that is not a plain reason is never repeated.
    match startup_error(b"{\"type\":\"fatal\",\"reason\":\"/home/someone/secret path\"}\n") {
        AdapterError::Http { reason } => assert!(!reason.contains("someone"), "{reason}"),
        other => panic!("{other:?}"),
    }
    match startup_error(b"{\"type\":\"fatal\",\"reason\":\"user@example.com\"}\n") {
        AdapterError::Http { reason } => assert_eq!(reason, "abacusai ended before it answered"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(startup_error(b""), AdapterError::Http { .. }));
}

#[test]
fn the_vendor_id_and_an_empty_id_name_the_account_default() {
    assert_eq!(chosen_model("abacusai"), None);
    assert_eq!(chosen_model(""), None);
    assert_eq!(chosen_model("  "), None);
    assert_eq!(chosen_model("some-model"), Some("some-model"));
}
