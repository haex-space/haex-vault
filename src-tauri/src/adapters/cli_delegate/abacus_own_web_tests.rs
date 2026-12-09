//! How use of the Abacus own web tools is detected, reported once to the chat and kept out of the settings.

use super::*;

/// Spec 102 FR-013: the chat learns once per start that Abacus used its own web access.
#[tokio::test]
async fn own_web_use_is_reported_to_the_chat_once() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&format!(
        "cat <<'EOF'\n{INIT_UNSUPERVISED}\n{OWN_WEB_SEARCH}\n{OWN_PAGE_FETCH}\n{HELLO}\n{OK_RESULT}\nEOF"
    ));
    let events = Arc::new(Mutex::new(Vec::new()));
    let adapter = fixture.adapter(&program, recording(&fixture, Arc::clone(&events)));
    let thread = uuid::Uuid::new_v4();
    let mut req = ungated("abacusai");
    req.thread_id = Some(thread);

    let (text, done, error) = collect(adapter.stream_chat(req).await.unwrap()).await;

    assert_eq!(text, "Hello");
    assert!(done.is_some() && error.is_none(), "{error:?}");
    let own: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "chat-delegate-own-web")
        .map(|(_, payload)| payload.clone())
        .collect();
    assert_eq!(
        own,
        vec![json!({ "threadId": thread, "delegateKind": "abacusDelegate" })]
    );
}

/// A job start has no chat: nothing is emitted for it.
#[tokio::test]
async fn own_web_use_of_a_job_start_is_not_emitted() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&format!(
        "cat <<'EOF'\n{INIT_UNSUPERVISED}\n{OWN_WEB_SEARCH}\n{HELLO}\n{OK_RESULT}\nEOF"
    ));
    let events = Arc::new(Mutex::new(Vec::new()));
    let adapter = fixture.adapter(&program, recording(&fixture, Arc::clone(&events)));

    collect(adapter.stream_chat(ungated("abacusai")).await.unwrap()).await;

    assert!(events
        .lock()
        .unwrap()
        .iter()
        .all(|(name, _)| name != "chat-delegate-own-web"));
}

#[test]
fn own_web_lines_are_recognised_and_other_collapsibles_are_not() {
    assert_eq!(parse_line(OWN_WEB_SEARCH), Line::OwnWeb);
    assert_eq!(parse_line(OWN_PAGE_FETCH), Line::OwnWeb);
    assert_eq!(
        parse_line(
            r#"{"type":"event","event":{"type":"collapsible","title":"Thinking","content":"x"}}"#
        ),
        Line::Other
    );
}

/// Spec 102 FR-009: the prompt asks Abacus not to use its own web tools, also without
/// haex-vault's server.
#[tokio::test]
async fn the_prompt_names_abacus_own_web_tools() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&ungated_body());
    let adapter = fixture.adapter(&program, fixture.context());

    collect(adapter.stream_chat(ungated("abacusai")).await.unwrap()).await;

    let sent: Value = serde_json::from_str(fixture.read("input").trim()).unwrap();
    let prompt = sent["message"]["content"].as_str().unwrap();
    assert!(prompt.contains("web_search_text_only"), "{prompt}");
    assert!(prompt.contains("scrape_url_content"), "{prompt}");
}

/// Spec 102 FR-005: the block is a settings file, never a variable: the command sets nothing
/// beyond containment.
#[test]
fn the_web_block_sets_no_environment_variable() {
    let dir = TempDir::new().unwrap();
    let runtime =
        DelegateRuntime::for_stub("abacusai", dir.path().join("vault-abacusai"), dir.path());
    let run = runtime.run_folder().unwrap();
    let settings = run.path().join(APPROVAL_SETTINGS_FILE);
    let envs = |cmd: &std::process::Command| {
        let mut envs: Vec<_> = cmd
            .get_envs()
            .map(|(k, v)| (k.to_owned(), v.map(|v| v.to_owned())))
            .collect();
        envs.sort();
        envs
    };
    for mode in [AutonomyMode::Standard, AutonomyMode::Ungated] {
        let command = build_command(&runtime, "abacusai", None, &settings, mode, &run);
        let mut contained = std::process::Command::new(&runtime.executable);
        runtime.contain(&mut contained, &run);
        assert_eq!(envs(command.as_std()), envs(&contained), "{mode:?}");
    }
}
