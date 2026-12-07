//! Requests that are refused, declined or left unanswered without creating or signing anything.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_would_fail_anyway_is_refused_without_a_question() {
    let mut fx = fixture();
    let web = entry(&fx, "Web", "https://example.de", &["web"]).await;
    let work = entry(&fx, "Work", "https://example.de", &["work"]).await;
    let in_scope = passkey(&fx, &web, "anna").await;
    let outside = passkey(&fx, &work, "boss").await;
    let rsa = PasskeyInput {
        item_id: Some(web.clone()),
        credential_id: STANDARD.encode(b"rsa-credential"),
        relying_party_id: "rsa.example.de".to_owned(),
        relying_party_name: None,
        user_name: Some("anna".to_owned()),
        user_display_name: None,
        user_handle: URL_SAFE_NO_PAD.encode(b"anna"),
        private_key: Zeroizing::new("AAAA".to_owned()),
        public_key: String::new(),
        algorithm: passkeys::RS256,
        sign_count: 0,
        is_discoverable: true,
        icon: None,
        color: None,
        nickname: None,
        created_at: None,
        last_used_at: None,
    };
    fx.db
        .write(move |tx| {
            passkeys::insert(tx, &rsa)
                .map(|_| ())
                .map_err(haex_crdt::Error::from)
        })
        .await
        .expect("rs256");
    let bridge = fx.bridge().await;
    let (mut socket, key, client) = approved_web(&mut fx, bridge.port(), 64).await;
    let std_id = |created: &PasskeyCreated| {
        STANDARD.encode(URL_SAFE_NO_PAD.decode(&created.credential_id).expect("id"))
    };

    let cases = [
        (
            "passkey-create",
            create_payload(json!({ "origin": null })),
            "ORIGIN_MISMATCH",
        ),
        (
            "passkey-create",
            create_payload(json!({ "origin": "https://example.de.evil.com" })),
            "ORIGIN_MISMATCH",
        ),
        (
            "passkey-get",
            get_payload(json!({ "origin": "https://evil.de" })),
            "ORIGIN_MISMATCH",
        ),
        (
            "passkey-create",
            create_payload(json!({ "excludeCredentials": [std_id(&in_scope)] })),
            "PASSKEY_EXCLUDED",
        ),
        (
            "passkey-get",
            get_payload(json!({
                "relyingPartyId": "rsa.example.de",
                "origin": "https://rsa.example.de",
            })),
            "UNSUPPORTED_ALGORITHM",
        ),
        (
            "passkey-get",
            get_payload(
                json!({ "allowCredentials": [{ "id": std_id(&outside), "type": "public-key" }] }),
            ),
            "NOT_FOUND",
        ),
    ];
    for (action, payload, code) in cases {
        let answer = call(&mut socket, &client, &key, action, payload).await;
        assert_eq!(error_code(&answer), code, "{action}");
    }
    fx.no_question().await;

    // A credential outside the scope does not exclude: the user is asked.
    let (id, _) = ask(
        &mut fx,
        &mut socket,
        &client,
        &key,
        "passkey-create",
        create_payload(json!({ "excludeCredentials": [std_id(&outside)] })),
    )
    .await;
    fx.answer_with(
        &id,
        BridgeAnswer::Presence(PresenceAnswer {
            confirm: false,
            choice: None,
            passphrase: None,
        }),
    );
    assert_eq!(
        error_code(&reply(&mut socket, &client).await),
        "USER_CANCELLED"
    );
    bridge.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn declining_running_out_or_leaving_creates_and_signs_nothing() {
    let mut fx = fixture_with_prompt_timeout(Duration::from_millis(500));
    let web = entry(&fx, "Web", "https://example.de", &["web"]).await;
    passkey(&fx, &web, "anna").await;
    let bridge = fx.bridge().await;
    let (mut socket, key, client) = approved_web(&mut fx, bridge.port(), 65).await;

    // A choice the question did not offer counts as declining.
    let (id, _) = ask(
        &mut fx,
        &mut socket,
        &client,
        &key,
        "passkey-create",
        create_payload(json!({})),
    )
    .await;
    let foreign = PresenceChoice::Entry {
        item_id: "not-offered".to_owned(),
        title: String::new(),
        url: None,
    };
    fx.answer_with(&id, confirm(&foreign, None));
    assert_eq!(
        error_code(&reply(&mut socket, &client).await),
        "USER_CANCELLED"
    );

    // Nobody answers.
    let (id, _) = ask(
        &mut fx,
        &mut socket,
        &client,
        &key,
        "passkey-get",
        get_payload(json!({})),
    )
    .await;
    assert_eq!(
        error_code(&reply(&mut socket, &client).await),
        "USER_CANCELLED"
    );
    assert!(fx
        .notices
        .lock()
        .expect("notices")
        .contains(&Notice::PromptCancelled(id)));
    assert_eq!(passkey_count(&fx).await, 1);

    // The page leaves while the question is open.
    let (id, _) = ask(
        &mut fx,
        &mut socket,
        &client,
        &key,
        "passkey-create",
        create_payload(json!({})),
    )
    .await;
    drop(socket);
    let gone = Notice::PromptCancelled(id.clone());
    for _ in 0..50 {
        if fx.notices.lock().expect("notices").contains(&gone) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(fx.notices.lock().expect("notices").contains(&gone));
    assert!(
        !fx.prompts
            .answer(&id, confirm(&PresenceChoice::NewEntry, None)),
        "the question is gone"
    );
    assert_eq!(passkey_count(&fx).await, 1);
    bridge.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reader_is_asked_to_write_before_it_is_asked_to_confirm() {
    let mut fx = fixture();
    let bridge = fx.bridge().await;
    let client = TestClient::new(66);
    let (mut socket, key) = approved_as(
        &mut fx,
        bridge.port(),
        &client,
        BridgeAccess::Read,
        None,
        None,
    )
    .await;
    let mut payload = create_payload(json!({}));
    payload["requestId"] = json!("w");
    send(&mut socket, client.request(&key, "passkey-create", payload)).await;
    let (id, question) = fx.next_question().await;
    let BridgeQuestion::Write(write) = question else {
        panic!("the write question first");
    };
    assert_eq!(write.method, "passkey-create");
    fx.answer_with(
        &id,
        BridgeAnswer::Write(WriteAnswer {
            allow: true,
            remember: false,
            default_tag: None,
        }),
    );
    let (id, question) = fx.next_question().await;
    assert!(matches!(question, BridgeQuestion::Presence(_)));
    fx.answer_with(&id, confirm(&PresenceChoice::NewEntry, None));
    let answer = reply(&mut socket, &client).await;
    assert_eq!(answer["success"], true, "{answer}");
    bridge.stop().await;
}
