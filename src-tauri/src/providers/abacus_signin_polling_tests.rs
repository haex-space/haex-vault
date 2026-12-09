//! Polling until the code is confirmed.

use super::*;

#[tokio::test]
async fn poll_goes_on_until_the_code_is_confirmed_and_returns_the_device_code() {
    let server = MockServer::start().await;
    mount_poll(&server, not_yet(), Some(2)).await;
    mount_poll(&server, confirmed(), None).await;

    let code = client(&server)
        .poll(
            &prompt(Duration::from_millis(20)),
            &CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(code.expose(), DEVICE_CODE);
    assert_eq!(poll_requests(&server).await, 3);
    // Each request carries the user code and nothing else.
    let requests = server.received_requests().await.unwrap();
    let sent: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(sent, json!({ "userCode": USER_CODE }));
}

#[tokio::test]
async fn poll_takes_both_shapes_of_not_confirmed_yet_for_longer_than_the_failure_limit() {
    // More waiting answers than the three failures that end a poll: none of them counts as one.
    let server = MockServer::start().await;
    mount_poll(&server, not_yet(), Some(4)).await;
    mount_poll(&server, not_yet_as_failure(), Some(4)).await;
    mount_poll(&server, confirmed(), None).await;

    let code = client(&server)
        .poll(
            &prompt(Duration::from_millis(10)),
            &CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(code.expose(), DEVICE_CODE);
    assert_eq!(poll_requests(&server).await, 9);
}

#[tokio::test]
async fn poll_with_an_empty_device_code_is_not_a_confirmation_and_counts_as_a_failure() {
    let server = MockServer::start().await;
    mount_poll(
        &server,
        json!({ "success": true, "result": { "deviceCode": "" } }),
        None,
    )
    .await;

    let error = client(&server)
        .poll(
            &prompt(Duration::from_millis(10)),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();

    assert_eq!(error, SigninError::Unexpected);
}

#[test]
fn the_wait_limit_is_ten_minutes() {
    assert_eq!(WAIT_LIMIT, Duration::from_secs(600));
}

// Real time, not a paused clock: the request timeout of the HTTP client runs on the same clock and
// would fire while a stand-in answer is still on its way.
#[tokio::test]
async fn poll_without_confirmation_until_the_limit_expires() {
    let server = MockServer::start().await;
    mount_poll(&server, not_yet(), None).await;
    let limit = Duration::from_millis(400);
    let started_at = std::time::Instant::now();

    let error = client(&server)
        .with_wait_limit(limit)
        .poll(
            &prompt(Duration::from_millis(50)),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();

    assert_eq!(error, SigninError::Expired);
    let waited = started_at.elapsed();
    assert!(waited >= limit, "gave up after {waited:?}");
    assert!(waited < Duration::from_secs(5), "waited {waited:?}");
    assert!(poll_requests(&server).await >= 2);
}
