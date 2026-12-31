//! How refused credentials, network failures, a missing credential or vault and the run folder cleanup end a run.

use super::*;

#[tokio::test]
async fn a_refused_credential_ends_as_invalid_credentials_and_nothing_is_retried() {
    let fixture = Fixture::new().await;
    let program =
        fixture.stub("echo '{\"type\":\"fatal\",\"reason\":\"not_authenticated\"}' >&2\nexit 1");
    let adapter = fixture.adapter(&program, fixture.context());

    let error = adapter
        .stream_chat(request("abacusai"))
        .await
        .err()
        .unwrap();

    assert!(
        matches!(&error, AdapterError::Unavailable { reason } if reason == &format!("{CREDENTIAL_REFUSED}: {ACCOUNT}")),
        "{error:?}"
    );
    assert!(!error.is_transient());
}

#[tokio::test]
async fn an_unreachable_service_ends_as_a_network_failure() {
    let fixture = Fixture::new().await;
    let program =
        fixture.stub("echo '{\"type\":\"fatal\",\"reason\":\"network_unreachable\"}' >&2\nexit 1");
    let adapter = fixture.adapter(&program, fixture.context());

    let error = adapter
        .stream_chat(request("abacusai"))
        .await
        .err()
        .unwrap();

    assert!(
        matches!(&error, AdapterError::Http { reason } if reason.contains("cannot be reached")),
        "{error:?}"
    );
}

#[tokio::test]
async fn without_a_credential_the_request_ends_as_not_connected_and_nothing_starts() {
    let fixture = Fixture::new().await;
    delegate_credential::delete(&fixture.db, "abacusai")
        .await
        .unwrap();
    let program = fixture.stub(&happy_body());
    let adapter = fixture.adapter(&program, fixture.context());

    let error = adapter
        .stream_chat(request("abacusai"))
        .await
        .err()
        .unwrap();

    assert!(
        matches!(&error, AdapterError::Unavailable { reason } if reason == &format!("{NOT_CONNECTED}: {ACCOUNT}")),
        "{error:?}"
    );
    assert!(
        !fixture.path("args").exists(),
        "the program was not started"
    );
    assert!(
        !fixture.run_root().exists() || fs::read_dir(fixture.run_root()).unwrap().next().is_none()
    );
}

#[tokio::test]
async fn a_context_without_the_vault_cannot_read_a_credential_and_starts_nothing() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&happy_body());
    let context = DelegateChatContext {
        database: None,
        ..fixture.context()
    };
    let adapter = fixture.adapter(&program, context);

    let error = adapter
        .stream_chat(request("abacusai"))
        .await
        .err()
        .unwrap();

    assert!(
        matches!(&error, AdapterError::Unavailable { reason } if reason == &format!("{NOT_CONNECTED}: {ACCOUNT}"))
    );
    assert!(!fixture.path("args").exists());
}

#[tokio::test]
async fn the_run_folder_is_removed_when_the_run_ends() {
    let fixture = Fixture::new().await;
    let program = fixture.stub(&happy_body());
    let adapter = fixture.adapter(&program, fixture.context());

    collect(adapter.stream_chat(request("abacusai")).await.unwrap()).await;

    // The folder goes with the spawned task, a moment after the last frame.
    for _ in 0..50 {
        let left = fs::read_dir(fixture.run_root()).map_or(0, Iterator::count);
        if left == 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the run folder is still there");
}
