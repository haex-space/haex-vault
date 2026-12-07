//! Spec 049, the password methods of the External Bridge against a real vault: filling and TOTP
//! (US2, T044, SC-002, SC-003) and saving, presets, the write question and the unsupported methods
//! (US3, T048, SC-009).

#[path = "common/bridge_fixture.rs"]
mod bridge_fixture;

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use bridge_fixture::*;
use haex_lib::browser_bridge::approvals::Status;
use haex_lib::browser_bridge::declaration::BridgeAccess;
use haex_lib::browser_bridge::prompts::{BridgeAnswer, BridgeQuestion, WriteAnswer};
use haex_lib::browser_bridge::protocol::PROTOCOL_VERSION;
use haex_lib::passwords::access::Caller;
use haex_lib::passwords::model::{ItemInput, PresetInput};

#[path = "browser_bridge_passwords/presets_and_create.rs"]
mod presets_and_create;
#[path = "browser_bridge_passwords/reading.rs"]
mod reading;
#[path = "browser_bridge_passwords/write_questions.rs"]
mod write_questions;

fn tags(list: &[&str]) -> Vec<String> {
    list.iter().map(|t| (*t).to_owned()).collect()
}

async fn create(fx: &Fixture, title: &str, url: &str, tag_list: &[&str], totp: bool) -> String {
    fx.service()
        .create_item(
            &Caller::User,
            &[],
            ItemInput {
                title: Some(title.to_owned()),
                url: Some(url.to_owned()),
                username: Some(format!("user-{title}")),
                password: Some(format!("pw-{title}")),
                otp_secret: totp.then(|| "JBSWY3DPEHPK3PXP".to_owned()),
                tags: tags(tag_list),
                ..ItemInput::default()
            },
            None,
        )
        .await
        .expect("create")
}

fn entry<'a>(reply: &'a Value, id: &str) -> Option<&'a Value> {
    reply["data"]["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .find(|e| e["id"] == id)
}

fn error_code(reply: &Value) -> &str {
    assert_eq!(reply["success"], false, "{reply}");
    reply["errorCode"].as_str().expect("errorCode")
}

// ---------------------------------------------------------------------------
// User Story 2: filling and TOTP
// ---------------------------------------------------------------------------

/// A read-only client that saves: the write question, answered with `answer`.
async fn save_as_reader(
    fx: &mut Fixture,
    seed: u8,
    answer: Option<WriteAnswer>,
) -> (Value, String) {
    let bridge = fx.bridge().await;
    let client = TestClient::new(seed);
    let (mut socket, key) = approved_as(
        fx,
        bridge.port(),
        &client,
        BridgeAccess::Read,
        Some(&["web"]),
        None,
    )
    .await;
    let mut payload = json!({ "title": "Shop", "url": "https://shop.de", "requestId": "w" });
    send(
        &mut socket,
        client.request(&key, "create-item", payload.take()),
    )
    .await;
    let (id, question) = fx.next_question().await;
    let BridgeQuestion::Write(question) = question else {
        panic!("a write question");
    };
    assert_eq!(question.method, "create-item");
    assert!(question.needs_default_tag);
    if let Some(answer) = answer {
        fx.answer_with(&id, BridgeAnswer::Write(answer));
    }
    let response = recv(&mut socket).await.expect("response");
    let reply = client.open(&response);
    bridge.stop().await;
    (reply, client.id)
}
