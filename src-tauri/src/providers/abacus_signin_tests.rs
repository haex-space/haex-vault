//! The Abacus sign-in client against a stand-in of the service (spec 096, T014).

use std::time::Duration;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{
    interval_from, Client, Prompt, Secret, SigninError, DEFAULT_INTERVAL, POLL_PATH, START_PATH,
    WAIT_LIMIT,
};

#[path = "abacus_signin_cancelling_and_failures_tests.rs"]
mod cancelling_and_failures;
#[path = "abacus_signin_polling_tests.rs"]
mod polling;
#[path = "abacus_signin_start_tests.rs"]
mod start;

const EMAIL: &str = "placeholder-person@example.invalid";
const DEVICE_ID: &str = "placeholder-device-id-of-signin-tests";
const USER_CODE: &str = "placeholder-user-code-of-signin-tests";
const DEVICE_CODE: &str = "placeholder-device-code-of-signin-tests";
const VERIFICATION_URI: &str = "https://signin.example.invalid/device";

fn started(interval: Value) -> Value {
    json!({
        "success": true,
        "result": {
            "verificationUri": VERIFICATION_URI,
            "userCode": USER_CODE,
            "pollingInterval": interval,
        }
    })
}

/// What the real service answers before the confirmation (measured, research §12).
fn not_yet() -> Value {
    json!({ "success": true, "result": { "chatWebUrl": "https://chat.example.invalid" } })
}

/// The shape the documentation of the flow implies.
fn not_yet_as_failure() -> Value {
    json!({ "success": false, "error": "not confirmed" })
}

fn confirmed() -> Value {
    json!({
        "success": true,
        "result": { "deviceCode": DEVICE_CODE, "chatWebUrl": "https://chat.example.invalid" }
    })
}

fn prompt(interval: Duration) -> Prompt {
    Prompt {
        uri: VERIFICATION_URI.to_string(),
        code: Secret::new(USER_CODE.to_string()),
        interval,
    }
}

fn email() -> Secret {
    Secret::new(EMAIL.to_string())
}

fn client(server: &MockServer) -> Client {
    Client::with_base(&server.uri()).unwrap()
}

/// A client for an address nobody listens on: the port was free a moment ago. (Dropping a
/// `MockServer` is no good for this, it goes back to a pool and keeps answering.)
async fn client_without_server() -> Client {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    Client::with_base(&format!("http://{address}")).unwrap()
}

async fn mount_start(server: &MockServer, answer: Value) {
    Mock::given(method("POST"))
        .and(path(START_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(server)
        .await;
}

async fn mount_poll(server: &MockServer, answer: Value, times: Option<u64>) {
    let mock = Mock::given(method("POST"))
        .and(path(POLL_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer));
    match times {
        Some(n) => mock.up_to_n_times(n).mount(server).await,
        None => mock.mount(server).await,
    }
}

async fn poll_requests(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == POLL_PATH)
        .count()
}

/// Every way the values can be printed; none may hold what is secret or personal.
fn assert_nothing_leaks(printed: &[String]) {
    for text in printed {
        for secret in [EMAIL, USER_CODE, DEVICE_CODE] {
            assert!(!text.contains(secret), "leaked in: {text}");
        }
    }
}
