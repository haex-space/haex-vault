//! The unsupervised mode that runs with the deny rules only, and the refusal of other modes.

use super::*;

#[tokio::test]
async fn gated_permissive_is_not_served_and_nothing_starts() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&happy_body());
    let adapter = fixture.adapter(&program, fixture.context());
    let mut asked = request("abacusai");
    asked.autonomy_mode = AutonomyMode::GatedPermissive;

    let error = adapter.stream_chat(asked).await.err().unwrap();

    match error {
        AdapterError::Unavailable { reason } => {
            assert_eq!(
                reason,
                "autonomy mode unavailable: vendor=abacusai; mode=gated_permissive"
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(!fixture.path("args").exists());
}

#[tokio::test]
async fn ungated_runs_unsupervised_with_the_deny_rules_only() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&ungated_body());
    let adapter = fixture.adapter(&program, fixture.context());

    let (text, done, error) =
        collect(adapter.stream_chat(ungated("abacusai")).await.unwrap()).await;

    assert_eq!(text, "Hello");
    assert!(done.is_some() && error.is_none(), "{error:?}");
    let args = fixture.read("args");
    let (args, settings_path) = args.trim().rsplit_once(' ').unwrap();
    assert_eq!(
        args,
        "-p --input-format stream-json --output-format stream-json --include-partial-messages \
         --permission-mode unsupervised --no-agents-md --settings"
    );
    assert!(
        settings_path.ends_with(&format!("/{APPROVAL_SETTINGS_FILE}")),
        "{settings_path}"
    );
    // The browser's deny rules only: nothing asks (spec 102 research R4).
    let settings: Value = serde_json::from_str(&fixture.read("settings")).unwrap();
    assert_eq!(
        settings,
        json!({ "permissions": {
            "deny": ["Bash(agent-browser *)", "Bash(agent-browser)", "Bash(npx *agent-browser*)"],
        } })
    );
    assert!(fixture
        .read("env")
        .contains(&format!("CODELLM_DEVICE_CODE={CODE}")));
}

#[tokio::test]
async fn ungated_rejects_what_the_program_still_asks_without_the_bridge() {
    let fixture = Fixture::new().await;
    let answer = fixture.path("answer");
    let program = fixture.stub(&approval_body(&answer, "ask_user_question").replacen(
        INIT,
        INIT_UNSUPERVISED,
        1,
    ));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let adapter = fixture.adapter(
        &program,
        fixture.answering(ApprovalDecision::Allow, seen.clone()),
    );

    let (_, done, error) = collect(adapter.stream_chat(ungated("abacusai")).await.unwrap()).await;

    assert!(done.is_some() && error.is_none(), "{error:?}");
    let reply: Value = serde_json::from_str(fixture.read("answer").trim()).unwrap();
    assert_eq!(reply["response"]["response"]["decision"], "reject");
    assert!(seen.lock().unwrap().is_empty(), "the bridge was not asked");
}

#[tokio::test]
async fn ungated_is_not_held_by_the_approval_gate() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&ungated_body());

    let stream = spawn_abacus_invocation_with_coverage(
        DelegateRuntime::for_stub("abacusai", &program, fixture.dir.path())
            .for_account(Some(ACCOUNT)),
        ungated("abacusai"),
        fixture.context(),
        "abacusai".to_string(),
        false,
    )
    .await
    .unwrap();
    let (text, done, _) = collect(stream).await;

    assert_eq!(text, "Hello");
    assert!(done.is_some());
}

#[tokio::test]
async fn an_init_in_another_mode_ends_the_run() {
    // Each served mode refuses the other's report; the flag names are not what `init` reports.
    for (asked, reported) in [
        (request("abacusai"), "YOLO"),
        (request("abacusai"), "supervise"),
        (ungated("abacusai"), "DEFAULT"),
        (ungated("abacusai"), "unsupervised"),
    ] {
        let fixture = Fixture::new().await;
        let program = fixture.stub(&format!(
            "cat <<'EOF'\n{{\"type\":\"system\",\"subtype\":\"init\",\"permission_mode\":\"{reported}\"}}\nEOF\nsleep 5"
        ));
        let adapter = fixture.adapter(&program, fixture.context());

        let (text, done, error) = collect(adapter.stream_chat(asked).await.unwrap()).await;

        assert!(text.is_empty() && done.is_none(), "{reported}");
        assert!(
            matches!(error, Some(StreamError::Model(_))),
            "{reported}: {error:?}"
        );
    }
}
