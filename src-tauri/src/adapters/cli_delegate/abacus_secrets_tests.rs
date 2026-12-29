//! That the device code and other credentials never remain in files or log lines, and that the command names the vault's own program.

use super::*;

#[tokio::test]
async fn no_file_of_the_vault_folder_holds_the_device_code_after_a_run() {
    let fixture = Fixture::new().await;
    // A program that does not record its own environment, as the stubs above do.
    let path = fixture.path("abacusai");
    fs::write(
        &path,
        format!("#!/bin/sh\nIFS= read -r first\ncat <<'EOF'\n{INIT}\n{HELLO}\n{OK_RESULT}\nEOF\n"),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let adapter = fixture.adapter(&path, fixture.context());

    collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;
    // The run folder goes with the task, a moment after the last frame.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;

    fn files(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                files(&path, found);
            } else {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    files(fixture.dir.path(), &mut found);
    for file in found {
        let bytes = fs::read(&file).unwrap_or_default();
        assert!(
            !bytes
                .windows(CODE.len())
                .any(|window| window == CODE.as_bytes()),
            "{} holds the device code",
            file.display()
        );
    }
}

#[test]
fn the_command_names_the_vaults_program_and_never_a_host_lookup() {
    let dir = TempDir::new().unwrap();
    let runtime =
        DelegateRuntime::for_stub("abacusai", dir.path().join("vault-abacusai"), dir.path());
    let run = runtime.run_folder().unwrap();

    let settings = run.path().join(APPROVAL_SETTINGS_FILE);
    let command = build_command(
        &runtime,
        "abacusai",
        None,
        &settings,
        AutonomyMode::Standard,
        &run,
    );

    assert_eq!(
        command.as_std().get_program(),
        dir.path().join("vault-abacusai").as_os_str()
    );
    let env: Vec<_> = command
        .as_std()
        .get_envs()
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    assert!(!env.iter().any(|name| name == "ABACUS_API_KEY"));
    assert!(
        !env.iter().any(|name| name == "CODELLM_DEVICE_CODE"),
        "set after containment, not here"
    );
}

#[tokio::test]
async fn after_a_connect_a_request_and_a_stop_no_log_line_holds_the_email_the_codes_or_the_request()
{
    use crate::providers::abacus_signin::{Client, Secret};
    use crate::providers::connect_abacus::connect;
    use tokio_util::sync::CancellationToken;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    crate::test_log::install();
    let fixture = Fixture::new().await;

    // Connect against a stand-in of the sign-in service.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/_authenticateDeviceForCodeLlm"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "success": true,
            "result": {
                "verificationUri": "https://example.invalid/device",
                "userCode": TRACE_USER_CODE,
                "pollingInterval": 1,
            },
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/_pollDeviceCode"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "success": true,
            "result": { "deviceCode": TRACE_DEVICE_CODE, "chatWebUrl": "https://example.invalid/chat" },
        })))
        .mount(&server)
        .await;
    let client = Client::with_base(&server.uri()).unwrap();
    let record = fixture_record(&fixture);
    connect(
        &client,
        &fixture.db,
        &record,
        &crate::providers::connect::SignInTarget::New {
            name: "Abacus AI".to_owned(),
        },
        &Secret::new(TRACE_EMAIL.to_owned()),
        &CancellationToken::new(),
        |_| {},
    )
    .await
    .expect("the connect succeeds");

    // A request that runs to its end, and one that is stopped on the way.
    let program = fixture.stub(&happy_body());
    let adapter = fixture.adapter(&program, fixture.context());
    let (_, done, error) = collect(adapter.stream_chat(trace_request()).await.unwrap()).await;
    assert!(done.is_some() && error.is_none(), "{error:?}");

    let slow = fixture.stub(&format!(
        "echo $$ > '{pid}'\ncat <<'EOF'\n{INIT}\nEOF\nsleep 30",
        pid = fixture.path("pid").display()
    ));
    let stopped = fixture.adapter(&slow, fixture.context());
    let stream = stopped.stream_chat(trace_request()).await.unwrap();
    let pid = fixture.read("pid").trim().to_owned();
    stream.abort_handle().abort();
    assert!(wait_until_gone(&pid).await, "the stopped program exited");
    drop(stream);

    // What the sign-in service and the HTTP stack log of their own is not haex-vault's trace: the
    // service received the address by design.
    let logs = crate::test_log::all_but(&["wiremock", "hyper", "reqwest"]);
    for needle in [
        TRACE_EMAIL,
        TRACE_USER_CODE,
        TRACE_DEVICE_CODE,
        TRACE_REQUEST,
    ] {
        assert!(!logs.contains(needle), "a log line holds {needle}");
    }
    let paths = [fixture.dir.path(), fixture._vault_dir.path()];
    for path in paths {
        let path = path.display().to_string();
        assert!(
            !logs.contains(&path),
            "a log line names a path of the vault"
        );
    }

    // The record of the vault keeps fixed text only.
    let text = fs::read_to_string(record.path()).expect("read the vault record");
    assert!(text.contains("connect_finished"));
    assert_eq!(text.matches("run_started").count(), 2);
    for needle in [
        TRACE_EMAIL,
        TRACE_USER_CODE,
        TRACE_DEVICE_CODE,
        TRACE_REQUEST,
    ] {
        assert!(!text.contains(needle), "the record holds {needle}");
    }
    for path in paths {
        let path = path.display().to_string();
        assert!(
            !text.contains(&path),
            "the record names a path of the vault"
        );
    }
}
