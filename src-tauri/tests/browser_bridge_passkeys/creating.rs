//! Creating passkeys through the bridge and verifying the user.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn passkey_create_with_a_new_entry_answers_like_a_platform_authenticator() {
    let mut fx = fixture();
    let login = entry(&fx, "Login", "https://www.example.de", &["web"]).await;
    entry(&fx, "Work", "https://example.de", &["work"]).await;
    entry(&fx, "Other", "https://other.de", &["web"]).await;
    let bridge = fx.bridge().await;
    let (mut socket, key, client) = approved_web(&mut fx, bridge.port(), 60).await;

    let payload = create_payload(json!({ "itemId": login }));
    let (id, question) = ask(
        &mut fx,
        &mut socket,
        &client,
        &key,
        "passkey-create",
        payload,
    )
    .await;
    assert_eq!(question.ceremony, PresenceCeremony::Create);
    assert_eq!(question.rp_id, "example.de");
    assert_eq!(question.rp_name.as_deref(), Some("Example"));
    assert_eq!(question.origin, ORIGIN);
    assert_eq!(question.user_name.as_deref(), Some("anna@example.de"));
    assert!(!question.require_uv);
    assert_eq!(
        question.challenge_hash,
        Sha256::digest(CHALLENGE)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    assert_eq!(question.choices.len(), 2, "{:?}", question.choices);
    assert_eq!(question.choices[0], PresenceChoice::NewEntry);
    assert!(matches!(
        &question.choices[1],
        PresenceChoice::Entry { item_id, .. } if *item_id == login
    ));

    fx.answer_with(&id, confirm(&PresenceChoice::NewEntry, None));
    let answer = reply(&mut socket, &client).await;
    assert_eq!(answer["success"], true, "{answer}");
    let data = &answer["data"];
    assert_eq!(data["transports"], json!(["internal"]));
    assert!(data["passkeyId"].as_str().is_some_and(|id| !id.is_empty()));
    assert!(!std_bytes(&data["credentialId"]).is_empty());
    assert!(!std_bytes(&data["publicKey"]).is_empty());
    assert_eq!(
        attested_flags(&std_bytes(&data["attestationObject"])),
        0x59,
        "BE, BS, AT and UP; no UV"
    );
    let client_data: Value =
        serde_json::from_slice(&std_bytes(&data["clientDataJson"])).expect("client data");
    assert_eq!(client_data["type"], "webauthn.create");
    assert_eq!(client_data["challenge"], URL_SAFE_NO_PAD.encode(CHALLENGE));
    assert_eq!(client_data["origin"], ORIGIN);

    // A new entry with the relying party's name and the default tag; the injected id is ignored.
    let headers = fx
        .service()
        .list_headers(&Caller::User, &[])
        .await
        .expect("headers");
    let haex_lib::passwords::service::Headers::Items(headers) = headers else {
        panic!("items");
    };
    let created = headers
        .iter()
        .find(|h| h.title.as_deref() == Some("Example"))
        .expect("the new entry");
    assert_eq!(created.tags.len(), 1);
    assert_eq!(created.tags[0].name, "web");
    let detail = fx
        .service()
        .get_item(&Caller::User, login)
        .await
        .expect("login");
    assert!(detail.passkeys.is_empty(), "the injected itemId is ignored");
    bridge.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn user_verification_takes_the_vault_password_and_a_wrong_one_creates_nothing() {
    let mut fx = fixture();
    let bridge = fx.bridge().await;
    let (mut socket, key, client) = approved_web(&mut fx, bridge.port(), 61).await;
    let required = json!({ "userVerification": "required" });

    let (id, question) = ask(
        &mut fx,
        &mut socket,
        &client,
        &key,
        "passkey-create",
        create_payload(required.clone()),
    )
    .await;
    assert!(question.require_uv);
    fx.answer_with(&id, confirm(&PresenceChoice::NewEntry, Some("falsch")));
    assert_eq!(
        error_code(&reply(&mut socket, &client).await),
        "USER_CANCELLED"
    );
    assert_eq!(passkey_count(&fx).await, 0);

    // No password where one is required counts the same.
    let (id, _) = ask(
        &mut fx,
        &mut socket,
        &client,
        &key,
        "passkey-create",
        create_payload(required.clone()),
    )
    .await;
    fx.answer_with(&id, confirm(&PresenceChoice::NewEntry, None));
    assert_eq!(
        error_code(&reply(&mut socket, &client).await),
        "USER_CANCELLED"
    );

    let (id, _) = ask(
        &mut fx,
        &mut socket,
        &client,
        &key,
        "passkey-create",
        create_payload(required),
    )
    .await;
    fx.answer_with(
        &id,
        confirm(&PresenceChoice::NewEntry, Some(VAULT_PASSWORD)),
    );
    let answer = reply(&mut socket, &client).await;
    assert_eq!(answer["success"], true, "{answer}");
    assert_eq!(
        attested_flags(&std_bytes(&answer["data"]["attestationObject"])),
        0x5d,
        "UP and UV"
    );
    assert_eq!(passkey_count(&fx).await, 1);
    bridge.stop().await;
}
