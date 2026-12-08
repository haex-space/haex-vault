//! Grant presets, creating items and the methods the bridge does not support.

use super::*;

// ---------------------------------------------------------------------------
// User Story 3: saving, presets, the write question
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_presets_reach_every_grant() {
    let mut fx = fixture();
    let bridge = fx.bridge().await;
    let client = TestClient::new(24);
    let (mut socket, key) = approved_as(
        &mut fx,
        bridge.port(),
        &client,
        BridgeAccess::Read,
        None,
        None,
    )
    .await;

    let none = call(&mut socket, &client, &key, "get-password-config", json!({})).await;
    assert_eq!(none["data"], json!({ "config": null, "presetName": null }));

    fx.service()
        .preset_save(
            &Caller::User,
            PresetInput {
                name: "Standard".to_owned(),
                length: 24,
                is_default: true,
                ..PresetInput::default()
            },
        )
        .await
        .expect("preset");
    let config = call(&mut socket, &client, &key, "get-password-config", json!({})).await;
    assert_eq!(config["data"]["presetName"], "Standard");
    let keys: Vec<&str> = config["data"]["config"]
        .as_object()
        .expect("config")
        .keys()
        .map(String::as_str)
        .collect();
    for key in [
        "length",
        "uppercase",
        "lowercase",
        "numbers",
        "symbols",
        "excludeChars",
        "usePattern",
        "pattern",
    ] {
        assert!(keys.contains(&key), "{key}");
    }
    assert_eq!(config["data"]["config"]["length"], 24);
    let presets = call(
        &mut socket,
        &client,
        &key,
        "get-password-presets",
        json!({}),
    )
    .await;
    assert_eq!(presets["data"]["presets"][0]["isDefault"], true);
    assert_eq!(presets["data"]["presets"][0]["name"], "Standard");
    bridge.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_item_takes_four_fields_and_the_default_tag() {
    let mut fx = fixture();
    let bridge = fx.bridge().await;
    let client = TestClient::new(25);
    let (mut socket, key) = approved_as(
        &mut fx,
        bridge.port(),
        &client,
        BridgeAccess::ReadWrite,
        Some(&["web"]),
        Some("web"),
    )
    .await;
    let reply = call(
        &mut socket,
        &client,
        &key,
        "create-item",
        json!({
            "title": "", "url": "https://shop.de/x", "username": "anna", "password": "geheim",
            "groupId": "g", "otpSecret": "JBSWY3DPEHPK3PXP", "iconBase64": "AAAA", "tags": ["other"]
        }),
    )
    .await;
    assert_eq!(reply["success"], true, "{reply}");
    assert_eq!(reply["data"]["title"], "shop.de");
    let id = reply["data"]["entryId"].as_str().expect("id").to_owned();
    let detail = fx
        .service()
        .get_item(&Caller::User, id.clone())
        .await
        .expect("entry");
    assert_eq!(detail.header.title.as_deref(), Some("shop.de"));
    assert_eq!(detail.header.url.as_deref(), Some("https://shop.de/x"));
    assert_eq!(detail.header.username.as_deref(), Some("anna"));
    assert_eq!(
        detail
            .header
            .tags
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["web"]
    );
    assert_eq!(detail.header.group_id, None);
    assert!(!detail.has_otp_secret);
    assert_eq!(detail.header.icon, None);
    let history = fx
        .service()
        .history_list(&Caller::User, id)
        .await
        .expect("history");
    assert_eq!(history.len(), 1, "a first state in the history");
    bridge.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unsupported_methods_and_targets_change_nothing() {
    let mut fx = fixture();
    let existing = create(&fx, "keep", "https://example.de", &["web"], false).await;
    let bridge = fx.bridge().await;
    let client = TestClient::new(26);
    let (mut socket, key) = approved(&mut fx, bridge.port(), &client).await;
    for action in [
        "update-item",
        "bookmarks-collections-list",
        "bookmarks-collection-create",
        "bookmarks-list",
        "bookmarks-upsert",
        "bookmarks-delete",
        "bookmarks-device-upsert",
        "delete-item",
    ] {
        let reply = call(
            &mut socket,
            &client,
            &key,
            action,
            json!({ "id": existing, "title": "changed", "name": "c" }),
        )
        .await;
        assert_eq!(error_code(&reply), "NOT_SUPPORTED", "{action}");
    }
    // Another target than the password manager (FR-029).
    let mut other = client.request(
        &key,
        "get-items",
        json!({ "url": "https://example.de", "requestId": "t" }),
    );
    other["extensionPublicKey"] = json!("abc");
    send(&mut socket, other).await;
    let response = recv(&mut socket).await.expect("response");
    let reply = client.open(&response);
    assert_eq!(error_code(&reply), "NOT_SUPPORTED");
    let detail = fx
        .service()
        .get_item(&Caller::User, existing)
        .await
        .expect("entry");
    assert_eq!(detail.header.title.as_deref(), Some("keep"));
    fx.no_question().await;
    bridge.stop().await;
}
