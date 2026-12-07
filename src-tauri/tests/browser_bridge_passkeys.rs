//! Spec 049, the passkey methods of the External Bridge against a real vault and real sockets (US4,
//! T064, SC-005 without a browser): a presence confirmation per ceremony, UP after confirming, UV
//! only with the vault password, and every request that would fail anyway refused without a
//! question.

#[path = "common/bridge_fixture.rs"]
mod bridge_fixture;

use std::time::Duration;

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use ciborium::Value as Cbor;
use p256::ecdsa::signature::Verifier as _;
use pkcs8::DecodePublicKey as _;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use bridge_fixture::*;
use haex_lib::browser_bridge::declaration::BridgeAccess;
use haex_lib::browser_bridge::prompts::{
    BridgeAnswer, BridgeQuestion, PresenceAnswer, PresenceCeremony, PresenceChoice,
    PresenceQuestion, WriteAnswer,
};
use haex_lib::browser_bridge::runtime::Notice;
use haex_lib::instances::passphrase::Passphrase;
use haex_lib::passwords::access::Caller;
use haex_lib::passwords::model::ItemInput;
use haex_lib::passwords::model_passkeys::{
    PasskeyCreateRequest, PasskeyCreated, PasskeyTarget, UserPresence,
};
use haex_lib::passwords::passkeys::{self, PasskeyInput};
use haex_lib::storage::query::Query as _;

#[path = "browser_bridge_passkeys/creating.rs"]
mod creating;
#[path = "browser_bridge_passkeys/get_and_list.rs"]
mod get_and_list;
#[path = "browser_bridge_passkeys/refusals.rs"]
mod refusals;

const ORIGIN: &str = "https://login.example.de";
const CHALLENGE: &[u8] = b"a challenge of the relying party";

async fn entry(fx: &Fixture, title: &str, url: &str, tags: &[&str]) -> String {
    fx.service()
        .create_item(
            &Caller::User,
            &[],
            ItemInput {
                title: Some(title.to_owned()),
                url: Some(url.to_owned()),
                tags: tags.iter().map(|t| (*t).to_owned()).collect(),
                ..ItemInput::default()
            },
            None,
        )
        .await
        .expect("entry")
}

/// A passkey made by the user at `item_id`, for `example.de`.
async fn passkey(fx: &Fixture, item_id: &str, user: &str) -> PasskeyCreated {
    fx.service()
        .passkey_create(
            &Caller::User,
            &[],
            PasskeyCreateRequest {
                target: PasskeyTarget::Existing(item_id.to_owned()),
                rp_id: "example.de".to_owned(),
                rp_name: "Example".to_owned(),
                origin: "https://example.de".to_owned(),
                user_handle: URL_SAFE_NO_PAD.encode(user.as_bytes()),
                user_name: user.to_owned(),
                user_display_name: None,
                challenge: URL_SAFE_NO_PAD.encode(b"c"),
                exclude_credentials: Vec::new(),
                pub_key_cred_params: vec![-7],
                discoverable: true,
                presence: UserPresence::None,
            },
        )
        .await
        .expect("passkey")
}

fn create_payload(extra: Value) -> Value {
    let mut payload = json!({
        "relyingPartyId": "example.de",
        "relyingPartyName": "Example",
        "userHandle": STANDARD.encode(b"anna-handle"),
        "userName": "anna@example.de",
        "userDisplayName": "Anna",
        "challenge": STANDARD.encode(CHALLENGE),
        "excludeCredentials": [],
        "requireResidentKey": true,
        "userVerification": "preferred",
        "origin": ORIGIN,
    });
    for (key, value) in extra.as_object().expect("object") {
        payload[key] = value.clone();
    }
    payload
}

fn get_payload(extra: Value) -> Value {
    let mut payload = json!({
        "relyingPartyId": "example.de",
        "challenge": STANDARD.encode(CHALLENGE),
        "userVerification": "preferred",
        "origin": ORIGIN,
    });
    for (key, value) in extra.as_object().expect("object") {
        payload[key] = value.clone();
    }
    payload
}

/// Sends a request and returns the presence question it raises.
async fn ask(
    fx: &mut Fixture,
    socket: &mut Socket,
    client: &TestClient,
    key: &str,
    action: &str,
    payload: Value,
) -> (String, PresenceQuestion) {
    let mut payload = payload;
    payload["requestId"] = json!(format!("r-{action}"));
    send(socket, client.request(key, action, payload)).await;
    let (id, question) = fx.next_question().await;
    let BridgeQuestion::Presence(question) = question else {
        panic!("a presence question, got {question:?}");
    };
    (id, question)
}

fn confirm(choice: &PresenceChoice, passphrase: Option<&str>) -> BridgeAnswer {
    BridgeAnswer::Presence(PresenceAnswer {
        confirm: true,
        choice: Some(choice.clone()),
        passphrase: passphrase.map(Passphrase::from),
    })
}

async fn reply(socket: &mut Socket, client: &TestClient) -> Value {
    let response = recv(socket).await.expect("a response");
    assert_eq!(response["type"], "response", "{response}");
    client.open(&response)
}

fn error_code(reply: &Value) -> &str {
    assert_eq!(reply["success"], false, "{reply}");
    reply["errorCode"].as_str().expect("errorCode")
}

fn std_bytes(value: &Value) -> Vec<u8> {
    STANDARD
        .decode(value.as_str().expect("text"))
        .expect("standard Base64")
}

/// The flags byte of the `authData` inside an attestation object.
fn attested_flags(attestation: &[u8]) -> u8 {
    let Cbor::Map(object) = ciborium::from_reader::<Cbor, _>(attestation).expect("CBOR") else {
        panic!("a map");
    };
    let fmt = object
        .iter()
        .find(|(k, _)| k.as_text() == Some("fmt"))
        .expect("fmt");
    assert_eq!(fmt.1.as_text(), Some("none"));
    let auth = object
        .iter()
        .find(|(k, _)| k.as_text() == Some("authData"))
        .expect("authData");
    auth.1.as_bytes().expect("bytes")[32]
}

async fn passkey_count(fx: &Fixture) -> i64 {
    fx.db
        .read(|q| {
            q.query_row("SELECT COUNT(*) FROM haex_passwords_passkeys", &[], |r| {
                r.get::<_, i64>(0)
            })
            .map(|n| n.unwrap_or(0))
        })
        .await
        .expect("count")
}

async fn approved_web(fx: &mut Fixture, port: u16, seed: u8) -> (Socket, String, TestClient) {
    let client = TestClient::new(seed);
    let (socket, key) = approved_as(
        fx,
        port,
        &client,
        BridgeAccess::ReadWrite,
        Some(&["web"]),
        Some("web"),
    )
    .await;
    (socket, key, client)
}
