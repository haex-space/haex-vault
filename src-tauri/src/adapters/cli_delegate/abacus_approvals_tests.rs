//! Forwarding tool requests to the approval bridge, answering them, and the rules of the permission modes.

use super::*;

#[tokio::test]
async fn a_tool_request_is_forwarded_to_the_approval_bridge_and_accepted_or_rejected() {
    for (decision, expected) in [
        (ApprovalDecision::Allow, "accept"),
        (ApprovalDecision::Deny, "reject"),
    ] {
        let fixture = Fixture::new().await;
        let answer = fixture.path("answer");
        let program = fixture.stub(&approval_body(&answer, "Bash"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let adapter = fixture.adapter(&program, fixture.answering(decision, seen.clone()));

        let (_, done, error) =
            collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;

        assert!(
            done.is_some() && error.is_none(),
            "the stream continues after the answer"
        );
        let reply: Value = serde_json::from_str(fixture.read("answer").trim()).unwrap();
        assert_eq!(reply["response"]["request_id"], "perm-1");
        assert_eq!(reply["response"]["response"]["decision"], expected);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "the bridge was asked once");
        assert_eq!(seen[0]["toolName"], "Bash");
    }
}

#[tokio::test]
async fn a_control_request_the_adapter_does_not_answer_gets_an_error_response() {
    let fixture = Fixture::new().await;
    let answer = fixture.path("answer");
    let program = fixture.stub(&format!(
        "cat <<'EOF'\n{INIT}\n{{\"type\":\"control_request\",\"request_id\":\"q-1\",\"request\":{{\"subtype\":\"something_new\"}}}}\nEOF\nIFS= read -r reply\nprintf '%s\\n' \"$reply\" > '{answer}'\ncat <<'EOF'\n{OK_RESULT}\nEOF",
        answer = answer.display(),
    ));
    let adapter = fixture.adapter(&program, fixture.context());

    let (_, done, _) = collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;

    assert!(done.is_some());
    let reply: Value = serde_json::from_str(fixture.read("answer").trim()).unwrap();
    assert_eq!(reply["response"]["subtype"], "error");
    assert_eq!(reply["response"]["request_id"], "q-1");
}

#[tokio::test]
async fn a_disconnect_during_a_response_does_not_disturb_it_and_the_next_request_is_refused() {
    let fixture = Fixture::new().await;
    // The program holds its own copy of the device code (in its environment), so deleting the entry
    // while it answers changes nothing for this response.
    let release = fixture.path("release-response");
    let program = fixture.stub(&format!(
        "cat <<'EOF'\n{INIT}\nEOF\nfor i in $(seq 1 500); do [ -e '{release}' ] && break; sleep 0.01; done\n[ -e '{release}' ] || exit 2\ncat <<'EOF'\n{HELLO}\n{OK_RESULT}\nEOF",
        release = release.display(),
    ));
    let adapter = fixture.adapter(&program, fixture.context());
    let stream = adapter.stream_chat(request("abacusai")).await.unwrap();

    delegate_credential::delete(&fixture.db, "abacusai")
        .await
        .unwrap();
    fs::write(&release, "deleted").unwrap();
    let (text, done, error) = collect(stream).await;

    assert_eq!(text, "Hello");
    assert!(done.is_some() && error.is_none(), "{error:?}");
    let next = adapter
        .stream_chat(request("abacusai"))
        .await
        .err()
        .unwrap();
    assert!(
        matches!(&next, AdapterError::Unavailable { reason } if reason == &format!("{NOT_CONNECTED}: {ACCOUNT}")),
        "{next:?}"
    );
}

#[tokio::test]
async fn a_read_only_and_a_changing_tool_are_each_asked_once_and_answered_without_a_persistent_variant(
) {
    for tool in ["Read", "Bash"] {
        for (decision, expected) in [
            (ApprovalDecision::Allow, "accept"),
            (ApprovalDecision::Deny, "reject"),
        ] {
            let fixture = Fixture::new().await;
            let answer = fixture.path("answer");
            let program = fixture.stub(&asking_body(&answer, &tool_request(tool)));
            let seen = Arc::new(Mutex::new(Vec::new()));
            let adapter = fixture.adapter(&program, fixture.answering(decision, seen.clone()));

            let (_, done, error) =
                collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;

            assert!(
                done.is_some() && error.is_none(),
                "{tool}: the stream continues after the answer ({error:?})"
            );
            let raw = fixture.read("answer");
            let reply: Value = serde_json::from_str(raw.trim()).unwrap();
            assert_eq!(
                reply["response"]["response"]["decision"], expected,
                "{tool}"
            );
            for word in PERSISTENT_WORDS {
                assert!(!raw.contains(word), "{tool}: the answer holds {word}");
            }
            assert_eq!(seen.lock().unwrap().len(), 1, "{tool}: asked once");
        }
    }
}

#[tokio::test]
async fn a_request_without_tool_fields_is_still_asked_for_and_never_allowed_on_its_own() {
    let fixture = Fixture::new().await;
    let answer = fixture.path("answer");
    let malformed = r#"{"type":"control_request","request_id":"perm-1","request":{"subtype":"can_use_tool","request":{}}}"#;
    let program = fixture.stub(&asking_body(&answer, malformed));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let adapter = fixture.adapter(
        &program,
        fixture.answering(ApprovalDecision::Deny, seen.clone()),
    );

    let (_, done, error) = collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;

    assert!(done.is_some() && error.is_none(), "{error:?}");
    let reply: Value = serde_json::from_str(fixture.read("answer").trim()).unwrap();
    assert_eq!(reply["response"]["response"]["decision"], "reject");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "the person was asked");
    assert_eq!(seen[0]["toolName"], "Abacus tool");
}

#[tokio::test]
async fn a_program_that_closes_its_input_before_the_answer_ends_the_request_without_an_accept() {
    let fixture = Fixture::new().await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    // The program asks and ends at once: the answer has nowhere to go.
    let program = fixture.stub(&format!(
        "cat <<'EOF'\n{INIT}\n{}\nEOF\nexit 0",
        tool_request("Bash")
    ));
    let adapter = fixture.adapter(
        &program,
        fixture.answering(ApprovalDecision::Allow, seen.clone()),
    );

    let (_, done, error) = collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;

    assert!(done.is_none(), "no result was reached");
    assert!(error.is_some(), "the request ends with an error");
}

#[tokio::test]
async fn a_haex_vault_tool_is_accepted_without_the_bridge_in_every_mode() {
    // haex-vault's server asks itself (agent profile and the chat's approval mode): asking here
    // too made every click of the agent browser a question, also with the browser in the profile.
    for (asked, init) in [
        (request("abacusai"), INIT),
        (ungated("abacusai"), INIT_UNSUPERVISED),
    ] {
        let fixture = Fixture::new().await;
        set_permission_mode(&fixture.db, "manual").await;
        let answer = fixture.path("answer");
        let program = fixture
            .stub(&asking_body(&answer, &mcp_request("haex", "mcp_call")).replacen(INIT, init, 1));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let adapter = fixture.adapter(
            &program,
            fixture.answering(ApprovalDecision::Deny, seen.clone()),
        );

        let (_, done, error) = collect(adapter.stream_chat(asked).await.unwrap()).await;

        assert!(done.is_some() && error.is_none(), "{init}: {error:?}");
        let reply: Value = serde_json::from_str(fixture.read("answer").trim()).unwrap();
        assert_eq!(reply["response"]["request_id"], "perm-5", "{init}");
        assert_eq!(
            reply["response"]["response"]["decision"], "accept",
            "{init}"
        );
        assert!(
            seen.lock().unwrap().is_empty(),
            "{init}: the bridge was not asked"
        );
    }
}

#[tokio::test]
async fn under_the_posture_that_blocks_sensitive_actions_a_changing_tool_gets_no_accept() {
    let fixture = Fixture::new().await;
    set_permission_mode(&fixture.db, "plan").await;
    let answer = fixture.path("answer");
    let program = fixture.stub(&asking_body(&answer, &tool_request("Bash")));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let context = DelegateChatContext {
        emit: Arc::new(move |event: &str, _payload: Value| {
            seen.lock().unwrap().push(event.to_owned());
        }),
        ..fixture.context()
    };
    let adapter = fixture.adapter(&program, context);

    let (_, done, error) = collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;

    assert!(done.is_some() && error.is_none(), "{error:?}");
    let reply: Value = serde_json::from_str(fixture.read("answer").trim()).unwrap();
    assert_eq!(reply["response"]["response"]["decision"], "reject");
    assert!(
        !requests
            .lock()
            .unwrap()
            .iter()
            .any(|event| event == "tool-permission-request"),
        "the posture refuses without asking"
    );
}
