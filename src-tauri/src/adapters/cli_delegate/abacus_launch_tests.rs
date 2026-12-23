//! The command line, environment and model choice with which the adapter starts the Abacus program.

use super::*;

#[tokio::test]
async fn the_command_line_is_the_contract_and_the_child_has_the_device_code_and_no_key() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&happy_body());
    let adapter = fixture.adapter(&program, fixture.context());

    let stream = adapter.stream_chat(request("abacusai")).await.unwrap();
    collect(stream).await;

    let args = fixture.read("args");
    let (args, settings_path) = args.trim().rsplit_once(' ').unwrap();
    assert_eq!(
        args,
        "-p --input-format stream-json --output-format stream-json --include-partial-messages \
         --permission-mode supervise --no-agents-md --settings"
    );
    assert!(
        settings_path.ends_with(&format!("/{APPROVAL_SETTINGS_FILE}")),
        "{settings_path}"
    );
    // Every tool call asks, a read-only one too (research §12), and the bundled browser is denied
    // (spec 102 research R4).
    let settings: Value = serde_json::from_str(&fixture.read("settings")).unwrap();
    assert_eq!(
        settings,
        json!({ "permissions": {
            "ask": ["*"],
            "deny": ["Bash(agent-browser *)", "Bash(agent-browser)", "Bash(npx *agent-browser*)"],
        } })
    );
    let env = fixture.read("env");
    assert!(
        env.contains(&format!("CODELLM_DEVICE_CODE={CODE}")),
        "the device code is set"
    );
    assert!(!env.contains("ABACUS_API_KEY"), "an API key is never set");
    assert!(env.contains("ABACUS_AUTO_UPDATE=off"));
}

#[tokio::test]
async fn with_the_gate_closed_standard_requests_are_unavailable_and_nothing_starts() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&format!(
        "echo started > '{}'\n{happy}",
        fixture.path("started").display(),
        happy = happy_body(),
    ));

    let error = match spawn_abacus_invocation_with_coverage(
        DelegateRuntime::for_stub("abacusai", &program, fixture.dir.path()),
        request("abacusai"),
        fixture.context(),
        "abacusai".to_string(),
        false,
    )
    .await
    {
        Err(error) => error,
        Ok(_) => panic!("a closed gate must not start the program"),
    };

    assert!(
        matches!(&error, AdapterError::Unavailable { reason } if reason == "delegate.approvals_unverified: abacusai"),
        "{error:?}"
    );
    assert!(!fixture.path("started").exists(), "nothing was spawned");
}

#[tokio::test]
async fn a_chosen_model_is_passed_on_and_the_account_default_is_not() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&happy_body());
    let adapter = fixture.adapter(&program, fixture.context());

    collect(adapter.stream_chat(request("some-model")).await.unwrap()).await;

    assert!(fixture.read("args").contains("--model some-model"));
}
