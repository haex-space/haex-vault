//! Spec 021 US1 scenario 4 on the HTTP way (issue #1336, SEC-5): only the user's "decline" mutes a
//! client until the vault closes. Any local program can register under another client's name on the
//! loopback port; a dialog whose page was closed or that reached no window must not mute the real client.

#[path = "common/mcp_fixture.rs"]
mod mcp_fixture;

use std::sync::Arc;
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;

use haex_lib::mcp_server::hello::CloseReason;
use haex_lib::mcp_server::prompts::RegistrationQuestion;
use haex_lib::mcp_server::server::Running;
use mcp_fixture::*;

const REDIRECT: &str = "http://127.0.0.1:1/callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
/// The name both the impostor and the real client give.
const NAME: &str = "Claude Code";

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("a client")
}

async fn http_server(fx: &mut Fixture) -> (Running, String) {
    fx.http_port = Some(0);
    let server = fx.server().await;
    let address = server.http_address().expect("the HTTP way runs");
    (server, format!("http://{address}"))
}

/// Questions reach the test again, through a new channel.
fn window_answers(fx: &mut Fixture) {
    let (tell, asked) = mpsc::unbounded_channel();
    fx.prompts.set_emitter(Arc::new(
        move |id: &str, question: &RegistrationQuestion| {
            tell.send((id.to_owned(), question.clone())).is_ok()
        },
    ));
    fx.asked = asked;
}

/// Registers a client under [`NAME`] and opens its authorization page; returns the page that waits
/// for the dialog.
async fn authorize(base: &str) -> url::Url {
    let registered: Value = http()
        .post(format!("{base}/oauth/register"))
        .json(&json!({ "client_name": NAME, "redirect_uris": [REDIRECT] }))
        .send()
        .await
        .expect("registered")
        .json()
        .await
        .expect("json");
    let client_id = registered["client_id"].as_str().expect("an id");
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes()));
    let auth_url = format!(
        "{base}/oauth/authorize?response_type=code&client_id={client_id}\
         &redirect_uri={}&code_challenge={challenge}&code_challenge_method=S256&state=s1",
        url::form_urlencoded::byte_serialize(REDIRECT.as_bytes()).collect::<String>()
    );
    let page = http().get(&auth_url).send().await.expect("the page");
    assert_eq!(page.status(), 200);
    let html = page.text().await.expect("html");
    let wait = html
        .split("url=")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the page refreshes")
        .to_owned();
    url::Url::parse(&auth_url)
        .expect("a url")
        .join(&wait)
        .expect("the wait url")
}

/// Follows the waiting page until haex-vault redirects; returns the redirect's `error`.
async fn redirect_error(wait: url::Url) -> Option<String> {
    for _ in 0..100 {
        let response = http().get(wait.clone()).send().await.expect("waiting");
        if response.status() == 302 {
            let location = response.headers()["location"]
                .to_str()
                .expect("a location")
                .to_owned();
            return url::Url::parse(&location)
                .expect("a url")
                .query_pairs()
                .find(|(key, _)| key == "error")
                .map(|(_, value)| value.into_owned());
        }
        assert_eq!(response.status(), 200);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("HaexVault never redirected");
}

/// The real client comes after the impostor: the user is asked about it.
async fn the_real_client_is_asked(fx: &mut Fixture, base: &str) {
    let wait = authorize(base).await;
    let (id, question) = fx.next_question().await;
    assert_eq!(question.client_name, NAME);
    fx.deny(&id, false);
    assert_eq!(redirect_error(wait).await.as_deref(), Some("access_denied"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_registration_dialog_whose_page_is_closed_mutes_nobody() {
    let mut fx = fixture();
    fx.limits.page_silence = Duration::from_millis(500);
    let (server, base) = http_server(&mut fx).await;
    authorize(&base).await;
    fx.next_question().await;
    let ended = async {
        while fx.prompts.waiting() > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(WAIT, ended)
        .await
        .expect("nobody waits for the dialog any more");
    the_real_client_is_asked(&mut fx, &base).await;
    server.stop(CloseReason::Disabled).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_registration_dialog_ends_when_the_access_from_outside_is_turned_off() {
    let mut fx = fixture();
    let (mut server, base) = http_server(&mut fx).await;
    authorize(&base).await;
    fx.next_question().await;
    server.set_external(false, None).await.expect("turned off");
    let ended = async {
        while fx.prompts.waiting() > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(WAIT, ended)
        .await
        .expect("nobody waits for the dialog any more");
    server.stop(CloseReason::Disabled).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_registration_no_window_heard_mutes_nobody() {
    let mut fx = fixture();
    let (server, base) = http_server(&mut fx).await;
    fx.prompts
        .set_emitter(Arc::new(|_: &str, _: &RegistrationQuestion| false));
    let wait = authorize(&base).await;
    assert_eq!(redirect_error(wait).await.as_deref(), Some("access_denied"));
    window_answers(&mut fx);
    the_real_client_is_asked(&mut fx, &base).await;
    server.stop(CloseReason::Disabled).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_declined_name_stays_declined_until_the_vault_closes() {
    let mut fx = fixture();
    let (server, base) = http_server(&mut fx).await;
    the_real_client_is_asked(&mut fx, &base).await;
    let wait = authorize(&base).await;
    assert_eq!(redirect_error(wait).await.as_deref(), Some("access_denied"));
    fx.no_question().await;
    server.stop(CloseReason::Disabled).await;
}
