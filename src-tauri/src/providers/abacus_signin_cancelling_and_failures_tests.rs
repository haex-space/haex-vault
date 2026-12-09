//! Cancelling, failed answers and what the printed values hold.

use super::*;

#[tokio::test]
async fn cancelling_stops_polling_at_once_and_sends_no_further_request() {
    let server = MockServer::start().await;
    mount_poll(&server, not_yet(), None).await;
    let cancel = CancellationToken::new();
    let signin = client(&server);
    let waiting = prompt(Duration::from_millis(50));

    let task = tokio::spawn({
        let cancel = cancel.clone();
        async move { signin.poll(&waiting, &cancel).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        poll_requests(&server).await >= 1,
        "polling should have begun"
    );

    cancel.cancel();
    let result = task.await.unwrap();
    assert_eq!(result.unwrap_err(), SigninError::Cancelled);
    let after_cancel = poll_requests(&server).await;

    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(poll_requests(&server).await, after_cancel);
}

#[tokio::test]
async fn cancelling_ends_a_request_that_is_under_way() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(POLL_PATH))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(not_yet())
                .set_delay(Duration::from_secs(10)),
        )
        .mount(&server)
        .await;
    let cancel = CancellationToken::new();
    let signin = client(&server);
    let waiting = prompt(Duration::from_secs(5));

    let task = tokio::spawn({
        let cancel = cancel.clone();
        async move { signin.poll(&waiting, &cancel).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    cancel.cancel();

    let result = tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .expect("cancel must not wait for the answer")
        .unwrap();
    assert_eq!(result.unwrap_err(), SigninError::Cancelled);
}

#[tokio::test]
async fn a_token_cancelled_before_polling_sends_nothing() {
    let server = MockServer::start().await;
    mount_poll(&server, not_yet(), None).await;
    let cancel = CancellationToken::new();
    cancel.cancel();

    let error = client(&server)
        .poll(&prompt(Duration::from_secs(5)), &cancel)
        .await
        .unwrap_err();

    assert_eq!(error, SigninError::Cancelled);
    assert_eq!(poll_requests(&server).await, 0);
}

#[tokio::test]
async fn poll_survives_a_failed_answer_between_good_ones() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(POLL_PATH))
        .respond_with(ResponseTemplate::new(502).set_body_string("bad gateway"))
        .up_to_n_times(2)
        .mount(&server)
        .await;
    mount_poll(&server, confirmed(), None).await;

    let code = client(&server)
        .poll(
            &prompt(Duration::from_millis(10)),
            &CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(code.expose(), DEVICE_CODE);
}

#[tokio::test]
async fn poll_gives_up_after_three_failed_answers_in_a_row() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(POLL_PATH))
        .respond_with(ResponseTemplate::new(502).set_body_string(format!("{USER_CODE} down")))
        .mount(&server)
        .await;

    let error = client(&server)
        .poll(
            &prompt(Duration::from_millis(10)),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();

    assert_eq!(error, SigninError::Unexpected);
    assert_eq!(poll_requests(&server).await, 3);
    assert_nothing_leaks(&[format!("{error}"), format!("{error:?}")]);
}

#[tokio::test]
async fn poll_with_the_server_gone_is_a_network_error() {
    let gone = client_without_server().await;

    let error = gone
        .poll(
            &prompt(Duration::from_millis(10)),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();

    assert_eq!(error, SigninError::Network);
}

#[tokio::test]
async fn nothing_printable_holds_the_email_the_user_code_or_the_device_code() {
    let server = MockServer::start().await;
    mount_start(&server, started(json!(5))).await;
    mount_poll(&server, confirmed(), None).await;
    let signin = client(&server);

    let prompt = signin.start(&email(), DEVICE_ID).await.unwrap();
    let device_code = signin
        .poll(&prompt, &CancellationToken::new())
        .await
        .unwrap();

    let secrets = [email(), prompt.code.clone(), device_code];
    let mut printed = vec![format!("{signin:?}"), format!("{prompt:?}")];
    for secret in &secrets {
        printed.push(format!("{secret:?}"));
        printed.push(format!("{secret}"));
        printed.push(format!("{secret:#?}"));
    }
    for error in [
        SigninError::Refused("vendor words".to_string()),
        SigninError::Network,
        SigninError::Expired,
        SigninError::Cancelled,
        SigninError::Unexpected,
    ] {
        printed.push(format!("{error}"));
        printed.push(format!("{error:?}"));
    }
    assert_nothing_leaks(&printed);

    // The address and the interval are for the screen, so they may be printed.
    assert!(format!("{prompt:?}").contains(VERIFICATION_URI));
}
