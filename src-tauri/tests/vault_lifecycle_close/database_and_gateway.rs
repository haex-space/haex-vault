//! What the vault file holds after a close, handles kept by clones, and the gateway once closed.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_vault_file_alone_holds_everything_even_when_a_clone_keeps_the_database_open() {
    let session = Session::active();
    // Written after the open, so it sits in the log until something folds it into the file.
    #[allow(clippy::disallowed_methods)]
    session
        .recorder
        .database
        .lock()
        .unwrap()
        .as_ref()
        .and_then(Weak::upgrade)
        .expect("the database")
        .with_connection(|conn| Ok(conn.execute_batch("CREATE TABLE written_late (x INTEGER);")?))
        .expect("write after the open");
    let clone = session.app_state.database().expect("a tracked handle");
    let (release, thread) = hold_on_a_thread(clone);
    let context = session.context(ClosePolicy::Exit);
    assert!(begin_close(&context));

    assert_eq!(finish_close(&context).await, DrainOutcome::Stuck);

    assert!(
        table_in_a_lone_copy(&session._dir.path().join("vault.db"), "written_late"),
        "a copy of the vault file alone is missing what the log still held"
    );
    release.send(()).expect("release");
    thread.join().expect("thread ends");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_database_handle_kept_by_the_loaded_model_does_not_hold_the_close_up() {
    let session = Session::active();
    *session.chat.session.lock().unwrap() = Some(ActiveSession {
        model_id: "delegate".into(),
        provider_id: None,
        provider_kind: ProviderKind::Local,
        adapter: Arc::new(AdapterHoldingTheDatabase {
            _database: session.app_state.database().expect("a tracked handle"),
        }),
        tokenizer_repo: String::new(),
        context_window: None,
        engine: None,
    });
    let context = session.context(ClosePolicy::Exit);
    assert!(begin_close(&context));

    // The session is let go before the drain waits, so the handle inside it cannot make the
    // drain run into its limit.
    let outcome = finish_close(&context).await;

    assert_eq!(outcome, DrainOutcome::Drained);
    assert_eq!(session.recorder.probe("end").database_refs, 0);
}

#[tokio::test]
async fn closing_before_any_vault_is_open_still_ends_the_process() {
    let session = Session::idle();
    let context = session.context(ClosePolicy::Exit);

    assert!(begin_close(&context));
    assert_eq!(finish_close(&context).await, DrainOutcome::Drained);

    session.recorder.wait_for("end:Exit");
    assert_eq!(
        session.recorder.events()[..2],
        ["page".to_string(), "announce:".to_string()]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_running_when_the_close_starts_ends_with_vault_closed() {
    let session = Session::active();
    let gate = session.gate.clone();
    let running = tokio::spawn(async move { gate.run(std::future::pending::<()>()).await });
    tokio::time::sleep(Duration::from_millis(20)).await;
    let context = session.context(ClosePolicy::Exit);

    assert!(begin_close(&context));

    let result = tokio::time::timeout(Duration::from_secs(1), running)
        .await
        .expect("the request ended at once")
        .expect("the task ended");
    assert!(matches!(result, Err(haex_lib::HaexError::VaultClosed)));
}

#[test]
fn after_the_close_the_gateway_rejects_a_vault_command() {
    let session = Session::active();
    let app = mock_builder()
        .manage(session.gate.clone())
        .invoke_handler(session.gate.wrap(tauri::generate_handler![list_threads]))
        .build(mock_context(noop_assets()))
        .expect("mock app");
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("mock webview");
    let invoke = || {
        get_ipc_response(
            &webview,
            InvokeRequest {
                cmd: "list_threads".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().expect("url"),
                body: InvokeBody::default(),
                headers: HeaderMap::new(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<serde_json::Value>().expect("json body"))
    };
    assert_eq!(
        invoke(),
        Ok("vault data".into()),
        "answered before the close"
    );
    VAULT_COMMAND_RAN.store(false, Ordering::SeqCst);

    assert!(begin_close(&session.context(ClosePolicy::Exit)));

    assert_eq!(invoke(), Err(serde_json::json!({ "kind": "VaultClosed" })));
    assert!(
        !VAULT_COMMAND_RAN.load(Ordering::SeqCst),
        "the command body never ran"
    );
}
