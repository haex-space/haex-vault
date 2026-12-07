//! Offering, listing and signing with passkeys within the scope of a site.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn passkey_get_offers_the_passkeys_and_signs_with_the_chosen_one() {
    let mut fx = fixture();
    let first = entry(&fx, "Anna", "https://example.de", &["web"]).await;
    let second = entry(&fx, "Ben", "https://example.de", &["web"]).await;
    passkey(&fx, &first, "anna").await;
    let ben = passkey(&fx, &second, "ben").await;
    let bridge = fx.bridge().await;
    let (mut socket, key, client) = approved_web(&mut fx, bridge.port(), 62).await;

    let (id, question) = ask(
        &mut fx,
        &mut socket,
        &client,
        &key,
        "passkey-get",
        get_payload(json!({})),
    )
    .await;
    assert_eq!(question.ceremony, PresenceCeremony::Get);
    assert_eq!(question.choices.len(), 2);
    let chosen = question
        .choices
        .iter()
        .find(|c| matches!(c, PresenceChoice::Passkey { user_name, .. } if user_name.as_deref() == Some("ben")))
        .expect("ben is offered")
        .clone();
    assert!(matches!(
        &chosen,
        PresenceChoice::Passkey { item_title, .. } if item_title.as_deref() == Some("Ben")
    ));
    fx.answer_with(&id, confirm(&chosen, None));
    let answer = reply(&mut socket, &client).await;
    assert_eq!(answer["success"], true, "{answer}");
    let data = &answer["data"];
    assert_eq!(
        URL_SAFE_NO_PAD.encode(std_bytes(&data["credentialId"])),
        ben.credential_id
    );
    assert_eq!(data["passkeyId"], json!(ben.passkey_id));
    assert_eq!(std_bytes(&data["userHandle"]), b"ben");
    let auth = std_bytes(&data["authenticatorData"]);
    assert_eq!(auth[32], 0x19, "UP, BE, BS");
    assert_eq!(&auth[33..37], &[0, 0, 0, 0], "the counter stays 0");
    let client_data = std_bytes(&data["clientDataJson"]);
    let mut message = auth.clone();
    message.extend_from_slice(&Sha256::digest(&client_data));
    let key_of_ben = p256::ecdsa::VerifyingKey::from_public_key_der(
        &URL_SAFE_NO_PAD.decode(&ben.public_key_spki).expect("spki"),
    )
    .expect("key");
    let signature = p256::ecdsa::Signature::from_der(&std_bytes(&data["signature"])).expect("DER");
    key_of_ben
        .verify(&message, &signature)
        .expect("the signature verifies");
    let detail = fx
        .service()
        .get_item(&Caller::User, second)
        .await
        .expect("ben");
    assert!(detail.passkeys[0].last_used_at.is_some());
    assert_eq!(detail.passkeys[0].sign_count, 0);
    bridge.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn passkey_list_gives_the_headers_in_the_scope_and_nothing_for_other_sites() {
    let mut fx = fixture();
    let web = entry(&fx, "Web", "https://example.de", &["web"]).await;
    let work = entry(&fx, "Work", "https://example.de", &["work"]).await;
    let mine = passkey(&fx, &web, "anna").await;
    passkey(&fx, &work, "boss").await;
    let bridge = fx.bridge().await;
    let (mut socket, key, client) = approved_web(&mut fx, bridge.port(), 63).await;

    let listed = call(
        &mut socket,
        &client,
        &key,
        "passkey-list",
        json!({ "relyingPartyId": "example.de" }),
    )
    .await;
    let passkeys = listed["data"]["passkeys"].as_array().expect("passkeys");
    assert_eq!(passkeys.len(), 1, "only the scope");
    let only = &passkeys[0];
    assert_eq!(
        URL_SAFE_NO_PAD.encode(std_bytes(&only["credentialId"])),
        mine.credential_id
    );
    assert_eq!(only["userName"], "anna");
    assert_eq!(only["isDiscoverable"], true);
    assert_eq!(only["itemId"], json!(web));
    let text = only.to_string();
    assert!(!text.contains("privateKey") && !text.contains("publicKey"));

    // A site without passkeys: the extension hands the sign-in to the browser (a security key).
    let other = call(
        &mut socket,
        &client,
        &key,
        "passkey-list",
        json!({ "relyingPartyId": "github.com" }),
    )
    .await;
    assert_eq!(other["data"]["passkeys"], json!([]));
    fx.no_question().await;
    bridge.stop().await;
}
