//! Reading items and TOTP codes through the bridge within the scope of a site.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_items_finds_the_site_in_the_scope_and_nothing_else() {
    let mut fx = fixture();
    let plain = create(&fx, "plain", "https://example.de", &["web"], false).await;
    let login = create(&fx, "login", "https://www.example.de/login", &["web"], true).await;
    let lookalike = create(&fx, "bad", "https://bad-example.de", &["web"], false).await;
    let untagged = create(&fx, "untagged", "https://example.de", &[], false).await;
    let trashed = create(&fx, "trashed", "https://example.de", &["web"], false).await;
    fx.service()
        .delete_item(&Caller::User, &[], trashed.clone())
        .await
        .expect("trash");
    // A username that points into an entry outside the scope (ADR-0009): the field is left out.
    let referencing = fx
        .service()
        .create_item(
            &Caller::User,
            &[],
            ItemInput {
                title: Some("ref".to_owned()),
                url: Some("https://example.de".to_owned()),
                username: Some(format!("{{${untagged}:username}}")),
                password: Some("pw-ref".to_owned()),
                tags: tags(&["web"]),
                ..ItemInput::default()
            },
            None,
        )
        .await
        .expect("create");

    let bridge = fx.bridge().await;
    let client = TestClient::new(21);
    let (mut socket, key) = approved_as(
        &mut fx,
        bridge.port(),
        &client,
        BridgeAccess::Read,
        Some(&["web"]),
        None,
    )
    .await;

    let reply = call(
        &mut socket,
        &client,
        &key,
        "get-items",
        json!({ "url": "https://login.example.de/x" }),
    )
    .await;
    assert_eq!(reply["success"], true, "{reply}");
    let found: Vec<&str> = reply["data"]["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .map(|e| e["id"].as_str().expect("id"))
        .collect();
    assert_eq!(found.len(), 3, "{found:?}");
    for id in [&plain, &login, &referencing] {
        assert!(found.contains(&id.as_str()), "{id} is a hit");
    }
    for id in [&lookalike, &untagged, &trashed] {
        assert!(!found.contains(&id.as_str()), "{id} is no hit");
    }

    let with_totp = entry(&reply, &login).expect("login");
    assert_eq!(with_totp["title"], "login");
    assert_eq!(with_totp["url"], "https://www.example.de/login");
    assert_eq!(with_totp["hasTotp"], true);
    assert_eq!(
        with_totp["fields"],
        json!({ "username": "user-login", "password": "pw-login", "otp": "TOTP" })
    );
    let text = reply.to_string();
    for forbidden in [
        "otpSecret",
        "JBSWY3DPEHPK3PXP",
        "note",
        "attachments",
        "passkeys",
    ] {
        assert!(
            !text.contains(forbidden),
            "{forbidden} must not reach the client"
        );
    }
    let with_reference = entry(&reply, &referencing).expect("ref");
    assert_eq!(with_reference["fields"], json!({ "password": "pw-ref" }));

    let only_otp = call(
        &mut socket,
        &client,
        &key,
        "get-items",
        json!({ "url": "example.de", "fields": ["otp"] }),
    )
    .await;
    let ids: Vec<&Value> = only_otp["data"]["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .collect();
    assert_eq!(ids.len(), 1);
    assert_eq!(ids[0]["id"], json!(login));

    let without_url = call(&mut socket, &client, &key, "get-items", json!({})).await;
    assert_eq!(error_code(&without_url), "INVALID_REQUEST");
    bridge.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_totp_gives_the_code_in_the_scope_and_the_same_answer_for_everything_else() {
    let mut fx = fixture();
    let login = create(&fx, "login", "https://example.de", &["web"], true).await;
    let no_totp = create(&fx, "plain", "https://example.de", &["web"], false).await;
    let outside = create(&fx, "outside", "https://example.de", &[], true).await;
    let bridge = fx.bridge().await;
    let client = TestClient::new(22);
    let (mut socket, key) = approved_as(
        &mut fx,
        bridge.port(),
        &client,
        BridgeAccess::Read,
        Some(&["web"]),
        None,
    )
    .await;

    let reply = call(
        &mut socket,
        &client,
        &key,
        "get-totp",
        json!({ "entryId": login }),
    )
    .await;
    assert_eq!(reply["success"], true, "{reply}");
    let code = reply["data"]["code"].as_str().expect("code");
    assert_eq!(code.len(), 6);
    assert!(code.chars().all(|c| c.is_ascii_digit()));
    assert!(reply["data"]["validFor"].as_u64().expect("validFor") <= 30);
    assert!(!reply.to_string().contains("JBSWY3DPEHPK3PXP"));

    let mut answers = Vec::new();
    for id in [&no_totp, &outside, &"missing".to_owned()] {
        let reply = call(
            &mut socket,
            &client,
            &key,
            "get-totp",
            json!({ "entryId": id }),
        )
        .await;
        answers.push((error_code(&reply).to_owned(), reply["error"].clone()));
    }
    assert!(answers.iter().all(|a| *a == answers[0]), "{answers:?}");
    assert_eq!(answers[0].0, "NOT_FOUND");
    bridge.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn get_items_in_a_large_vault_answers_quickly() {
    // SC-002: 5 000 entries, 20 hits, under 500 ms (the seeding takes most of the ten seconds).
    let mut fx = fixture();
    for n in 0..5_000 {
        let url = if n < 20 {
            format!("https://s{n}.example.de")
        } else {
            format!("https://site{n}.example.org")
        };
        create(&fx, &format!("e{n}"), &url, &["web"], false).await;
    }
    let bridge = fx.bridge().await;
    let client = TestClient::new(23);
    let (mut socket, key) = approved(&mut fx, bridge.port(), &client).await;
    let started = Instant::now();
    let reply = call(
        &mut socket,
        &client,
        &key,
        "get-items",
        json!({ "url": "https://example.de" }),
    )
    .await;
    let took = started.elapsed();
    assert_eq!(
        reply["data"]["entries"].as_array().expect("entries").len(),
        20
    );
    assert!(took < Duration::from_millis(500), "get-items took {took:?}");
    bridge.stop().await;
}
