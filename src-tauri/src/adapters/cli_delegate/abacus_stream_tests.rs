//! How the text and the result of a turn become the chat stream.

use super::*;
use crate::adapters::cli_delegate::accounts_tests::Subjects;

#[tokio::test]
async fn the_user_line_is_written_and_text_and_the_result_become_the_chat_stream() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&happy_body());
    let runtime = DelegateRuntime::for_stub_version("abacusai", fixture.dir.path(), "1.0.0");
    let version = VaultPaths::new(fixture.dir.path())
        .cli_tool_dir("stub", "abacusai")
        .join("1.0.0");
    let confirmed = version.join(CONFIRMED_FILE);
    fs::create_dir_all(runtime.executable.parent().expect("program directory")).unwrap();
    fs::rename(program, &runtime.executable).unwrap();
    assert!(!confirmed.exists());
    let adapter = CliDelegateAdapter::new(
        DelegateVendor::Abacus,
        Vec::new(),
        runtime,
        Some(fixture.context()),
    )
    .for_provider(ACCOUNT);

    let mut stream = adapter.stream_chat(request("abacusai")).await.unwrap();
    let (text, done, error) = collect(&mut stream).await;
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while stream.next().await.is_some() {}
    })
    .await
    .expect("the successful run finishes its cleanup");

    let sent: Value = serde_json::from_str(fixture.read("input").trim()).unwrap();
    assert_eq!(sent["type"], "user");
    assert!(sent["message"]["content"]
        .as_str()
        .unwrap()
        .contains("say hi"));
    assert_eq!(text, "Hello");
    assert!(
        confirmed.is_file(),
        "the first successful run confirms the version"
    );
    assert!(error.is_none(), "{error:?}");
    match done {
        Some(StreamChunk::Done {
            prompt_tokens,
            completion_tokens,
            finish_reason,
            ..
        }) => {
            assert_eq!(prompt_tokens, Some(3));
            assert_eq!(completion_tokens, Some(2));
            assert_eq!(finish_reason.as_deref(), Some("complete"));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_turn_answered_without_partial_events_still_has_its_text() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&format!("cat <<'EOF'\n{INIT}\n{OK_RESULT}\nEOF"));
    let adapter = fixture.adapter(&program, fixture.context());

    let (text, done, _) = collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;

    assert_eq!(text, "Hello");
    assert!(done.is_some());
}

#[tokio::test]
async fn unknown_message_types_and_garbage_are_ignored() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&format!(
        "cat <<'EOF'\n{INIT}\n{{\"type\":\"never_seen_before\"}}\nnot json\n{HELLO}\n{OK_RESULT}\nEOF"
    ));
    let adapter = fixture.adapter(&program, fixture.context());

    let (text, done, error) =
        collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;

    assert_eq!(text, "Hello");
    assert!(done.is_some() && error.is_none());
}

#[tokio::test]
async fn an_errored_result_ends_the_stream_with_the_model_error() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&format!(
        "cat <<'EOF'\n{INIT}\n{{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\"result\":\"x\",\"errors\":[\"out of credits\"]}}\nEOF"
    ));
    let adapter = fixture.adapter(&program, fixture.context());

    let (_, done, error) = collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;

    assert!(done.is_none());
    assert!(matches!(error, Some(StreamError::Model(message)) if message == "out of credits"));
}

/// Spec 128 SC-001 and SC-003 for Abacus AI: chat requests of two accounts, one after the other and
/// at the same time, each with its own device code; an account from before needs no new sign-in.
#[tokio::test]
async fn two_accounts_chat_with_their_own_device_code() {
    const OTHER: uuid::Uuid = uuid::Uuid::from_u128(2);
    let fixture = Fixture::new().await;
    delegate_credential::save(
        &fixture.db,
        "abacusai",
        KIND_DEVICE_CODE,
        "code-of-the-other",
        OTHER,
        false,
    )
    .await
    .unwrap();
    // A program per account: each writes to its own file, so swapped codes would show.
    let recording = |name: &str| {
        let seen = fixture.path(&format!("codes-{name}"));
        let program = fixture.stub(&format!(
            "echo \"$CODELLM_DEVICE_CODE\" >> '{}'\n{}",
            seen.display(),
            happy_body()
        ));
        let own = fixture.path(&format!("abacusai-{name}"));
        fs::rename(program, &own).unwrap();
        (own, seen)
    };
    let (program, seen) = recording("one");
    let (other_program, other_seen) = recording("other");
    let subjects = Arc::new(Subjects::default());
    let run = |account, program: &Path| {
        let context = DelegateChatContext {
            haex: Some(subjects.clone()),
            ..fixture.context()
        };
        let adapter = fixture.adapter(program, context).for_provider(account);
        async move {
            let mut stream = adapter.stream_chat(request("abacusai")).await.unwrap();
            while stream.next().await.is_some() {}
        }
    };
    let subject = |account: uuid::Uuid| format!("{account}:abacusai");
    let asked = || std::mem::take(&mut *subjects.0.lock().unwrap());

    run(ACCOUNT, &program).await;
    assert_eq!(asked(), [subject(ACCOUNT)]);
    run(OTHER, &other_program).await;
    assert_eq!(asked(), [subject(OTHER)]);
    tokio::join!(run(ACCOUNT, &program), run(OTHER, &other_program));
    let mut both = asked();
    both.sort();
    assert_eq!(both, [subject(ACCOUNT), subject(OTHER)]);

    assert_eq!(
        fs::read_to_string(seen).unwrap(),
        format!("{CODE}\n{CODE}\n")
    );
    assert_eq!(
        fs::read_to_string(other_seen).unwrap(),
        "code-of-the-other\ncode-of-the-other\n"
    );
}
