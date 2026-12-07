//! Starting the sign-in and reading the prompt and interval from the answer.

use super::*;

#[tokio::test]
async fn start_sends_email_and_device_id_and_returns_the_prompt() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(START_PATH))
        .and(body_json(json!({ "email": EMAIL, "deviceId": DEVICE_ID })))
        .respond_with(ResponseTemplate::new(200).set_body_json(started(json!(7))))
        .expect(1)
        .mount(&server)
        .await;

    let prompt = client(&server).start(&email(), DEVICE_ID).await.unwrap();

    assert_eq!(prompt.uri, VERIFICATION_URI);
    assert_eq!(prompt.code.expose(), USER_CODE);
    assert_eq!(prompt.interval, Duration::from_secs(7));
}

#[tokio::test]
async fn start_with_a_refusal_carries_the_vendors_text() {
    let server = MockServer::start().await;
    mount_start(
        &server,
        json!({ "success": false, "error": "No account for this address" }),
    )
    .await;

    let error = client(&server)
        .start(&email(), DEVICE_ID)
        .await
        .unwrap_err();

    assert_eq!(
        error,
        SigninError::Refused("No account for this address".to_string())
    );
    assert!(error.to_string().contains("No account for this address"));
}

#[tokio::test]
async fn start_with_a_refusal_that_echoes_the_email_does_not_expose_it() {
    let server = MockServer::start().await;
    mount_start(
        &server,
        json!({ "success": false, "error": format!("No account for {EMAIL}") }),
    )
    .await;

    let error = client(&server)
        .start(&email(), DEVICE_ID)
        .await
        .unwrap_err();

    assert_eq!(error, SigninError::Refused("no reason given".to_string()));
    assert!(!error.to_string().contains(EMAIL));
    assert!(!format!("{error:?}").contains(EMAIL));
}

#[tokio::test]
async fn start_with_a_refusal_without_text_uses_a_fixed_one() {
    let server = MockServer::start().await;
    mount_start(&server, json!({ "success": false })).await;

    let error = client(&server)
        .start(&email(), DEVICE_ID)
        .await
        .unwrap_err();

    assert!(matches!(error, SigninError::Refused(text) if !text.is_empty()));
}

#[tokio::test]
async fn start_with_an_error_status_and_the_refusal_in_the_body_is_a_refusal() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(START_PATH))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({ "success": false, "error": "bad" })),
        )
        .mount(&server)
        .await;

    let error = client(&server)
        .start(&email(), DEVICE_ID)
        .await
        .unwrap_err();

    assert_eq!(error, SigninError::Refused("bad".to_string()));
}

#[tokio::test]
async fn start_with_a_malformed_answer_is_unexpected_and_echoes_nothing() {
    let server = MockServer::start().await;
    // Valid JSON of the wrong shape: it holds the user code but no address.
    mount_start(
        &server,
        json!({ "success": true, "result": { "userCode": USER_CODE } }),
    )
    .await;
    let shaped = client(&server)
        .start(&email(), DEVICE_ID)
        .await
        .unwrap_err();

    let other = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(START_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!("<html>{USER_CODE}")))
        .mount(&other)
        .await;
    let not_json = client(&other).start(&email(), DEVICE_ID).await.unwrap_err();

    assert_eq!(shaped, SigninError::Unexpected);
    assert_eq!(not_json, SigninError::Unexpected);
    assert_nothing_leaks(&[
        format!("{shaped}"),
        format!("{shaped:?}"),
        format!("{not_json}"),
        format!("{not_json:?}"),
    ]);
}

#[tokio::test]
async fn start_when_the_server_is_gone_is_a_network_error() {
    let gone = client_without_server().await;

    let error = gone.start(&email(), DEVICE_ID).await.unwrap_err();

    assert_eq!(error, SigninError::Network);
}

#[test]
fn interval_missing_or_zero_falls_back_to_five_seconds_and_the_rest_is_clamped() {
    assert_eq!(DEFAULT_INTERVAL, Duration::from_secs(5));
    assert_eq!(interval_from(None), Duration::from_secs(5));
    assert_eq!(interval_from(Some(0.0)), Duration::from_secs(5));
    assert_eq!(interval_from(Some(-3.0)), Duration::from_secs(5));
    assert_eq!(interval_from(Some(f64::NAN)), Duration::from_secs(5));
    assert_eq!(interval_from(Some(0.2)), Duration::from_secs(1));
    assert_eq!(interval_from(Some(9.0)), Duration::from_secs(9));
    assert_eq!(interval_from(Some(1000.0)), Duration::from_secs(60));
}

#[tokio::test]
async fn start_reads_the_interval_from_the_answer() {
    for (sent, expected) in [
        (json!(0), 5),
        (json!(null), 5),
        (json!(1000), 60),
        (json!(12), 12),
    ] {
        let server = MockServer::start().await;
        mount_start(&server, started(sent)).await;
        let prompt = client(&server).start(&email(), DEVICE_ID).await.unwrap();
        assert_eq!(prompt.interval, Duration::from_secs(expected));
    }
    // A missing field, not only a null one.
    let server = MockServer::start().await;
    mount_start(
        &server,
        json!({ "success": true, "result": { "verificationUri": VERIFICATION_URI, "userCode": USER_CODE } }),
    )
    .await;
    let prompt = client(&server).start(&email(), DEVICE_ID).await.unwrap();
    assert_eq!(prompt.interval, Duration::from_secs(5));
}
