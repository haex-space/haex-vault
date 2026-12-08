//! The question a read-only client is asked before it writes, and how answers are remembered.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reader_is_asked_before_it_writes_and_a_no_changes_nothing() {
    let mut fx = fixture();
    let (reply, _) = save_as_reader(
        &mut fx,
        27,
        Some(WriteAnswer {
            allow: false,
            remember: false,
            default_tag: None,
        }),
    )
    .await;
    assert_eq!(error_code(&reply), "PERMISSION_DENIED");
    assert_eq!(
        fx.service()
            .list_headers(&Caller::User, &[])
            .await
            .map(|h| match h {
                haex_lib::passwords::service::Headers::Items(items) => items.len(),
                _ => usize::MAX,
            })
            .expect("headers"),
        0
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn allowing_with_remember_widens_the_approval_for_good() {
    let mut fx = fixture();
    let (reply, client_id) = save_as_reader(
        &mut fx,
        28,
        Some(WriteAnswer {
            allow: true,
            remember: true,
            default_tag: Some("web".to_owned()),
        }),
    )
    .await;
    assert_eq!(reply["success"], true, "{reply}");
    let Some(stored) = fx.stored(&client_id).await else {
        panic!("remembered");
    };
    let Status::Allowed(approval) = stored.status else {
        panic!("allowed");
    };
    assert_eq!(approval.access, BridgeAccess::ReadWrite);
    assert_eq!(approval.default_tag.as_deref(), Some("web"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_remembered_no_to_writing_holds_without_a_question() {
    let mut fx = fixture();
    let bridge = fx.bridge().await;
    let client = TestClient::new(29);
    let (mut socket, key) = approved_as(
        &mut fx,
        bridge.port(),
        &client,
        BridgeAccess::Read,
        Some(&["web"]),
        None,
    )
    .await;
    send(
        &mut socket,
        client.request(
            &key,
            "create-item",
            json!({ "title": "a", "requestId": "1" }),
        ),
    )
    .await;
    let (id, _) = fx.next_question().await;
    fx.answer_with(
        &id,
        BridgeAnswer::Write(WriteAnswer {
            allow: false,
            remember: true,
            default_tag: None,
        }),
    );
    let first = client.open(&recv(&mut socket).await.expect("response"));
    assert_eq!(error_code(&first), "PERMISSION_DENIED");
    let second = call(
        &mut socket,
        &client,
        &key,
        "create-item",
        json!({ "title": "b" }),
    )
    .await;
    assert_eq!(error_code(&second), "PERMISSION_DENIED");
    fx.no_question().await;
    bridge.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_declaration_without_writing_is_refused_without_a_question() {
    let mut fx = fixture();
    let bridge = fx.bridge().await;
    let client = TestClient::new(30);
    let mut socket = extension(bridge.port()).await;
    send(
        &mut socket,
        client.handshake_with(
            PROTOCOL_VERSION,
            json!({ "core": { "passwords": [{ "target": "*", "operation": "read" }] } }),
        ),
    )
    .await;
    let first = recv(&mut socket).await.expect("answer");
    let (id, _) = fx.next_question().await;
    fx.answer_with(
        &id,
        BridgeAnswer::Approval(haex_lib::browser_bridge::prompts::ApprovalAnswer {
            allow: true,
            remember: true,
            access: Some(BridgeAccess::Read),
            scope_tags: None,
            default_tag: None,
        }),
    );
    assert_eq!(recv(&mut socket).await.expect("update")["authorized"], true);
    let key = first["serverPublicKey"].as_str().expect("key").to_owned();
    let reply = call(
        &mut socket,
        &client,
        &key,
        "create-item",
        json!({ "title": "a" }),
    )
    .await;
    assert_eq!(error_code(&reply), "PERMISSION_DENIED");
    fx.no_question().await;
    bridge.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unanswered_write_question_times_out() {
    let mut fx = fixture_with_prompt_timeout(Duration::from_millis(1000));
    let bridge = fx.bridge().await;
    let client = TestClient::new(31);
    let (mut socket, key) = approved_as(
        &mut fx,
        bridge.port(),
        &client,
        BridgeAccess::Read,
        None,
        None,
    )
    .await;
    send(
        &mut socket,
        client.request(
            &key,
            "create-item",
            json!({ "title": "a", "requestId": "1" }),
        ),
    )
    .await;
    fx.next_question().await;
    let reply = client.open(&recv(&mut socket).await.expect("response"));
    assert_eq!(error_code(&reply), "PERMISSION_PROMPT_TIMEOUT");
    bridge.stop().await;
}
