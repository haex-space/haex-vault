//! What a stranger's first message leaves behind and how accepting sends the answer and the waiting messages.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stranger_leaves_one_request_and_nothing_of_its_messages() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let anna = ChatDevice::genesis(std::slice::from_ref(&url));
    let ben = ChatDevice::genesis(&[url]);
    ben.learn(&anna).await;
    anna.enable_files(&blossom.url, None);
    ben.enable_files(&blossom.url, None);
    anna.start().await;
    ben.start().await;

    ben.send(&anna, "Hallo, wir kennen uns vom Markt");
    eventually("the request", || {
        list(&anna, true)
            .first()
            .is_some_and(|request| request.request_last_at.is_some())
    })
    .await;
    // The later knocks come a second later by Anna's clock.
    anna.clock.advance(1_000);
    ben.send(&anna, "Bist du da?");
    let files = ben.session.files.get().expect("files").clone();
    files
        .send(
            &ben.me,
            ben.thread_with(&anna),
            &envelope::new_event_id(),
            "Hier der Plan",
            vec![Picked::in_memory(
                "Plan.pdf",
                "application/pdf",
                b"%PDF-1.7 the plan".to_vec(),
                false,
            )],
        )
        .await
        .expect("send the file");
    ben.session.kick.notify_one();
    // Every knock has arrived once Ben's three messages are _sent_ and a moment passed.
    eventually("Ben's messages taken by the Nostr-Relay", || {
        let sent = ben.messages_with(&anna);
        sent.len() == 3 && sent.iter().all(|m| m.delivery == Some(DeliveryState::Sent))
    })
    .await;
    tokio::time::sleep(Duration::from_secs(3)).await;

    let requests = list(&anna, true);
    assert_eq!(requests.len(), 1, "one request per vault: {requests:?}");
    assert_eq!(requests[0].state, ConversationState::Request);
    assert_eq!(requests[0].peer_contact_id, None);
    assert_eq!(
        requests[0].peer_card_name.as_deref(),
        Some(ben.card().card.name.as_str()),
        "the name comes from the carried card"
    );
    assert!(list(&anna, false).is_empty(), "not in the list itself");
    assert_eq!(rows_from(&anna, &ben), (0, 0), "nothing of the messages");
    assert!(anna.messages_with(&ben).is_empty());
    let thread = anna.thread_with(&ben);
    let (first, last): (Option<i64>, Option<i64>) = anna
        .db
        .read_blocking(move |r| {
            Ok(r.query_row(
                "SELECT request_first_at, request_last_at FROM chat_threads WHERE id = ?1",
                params![thread.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?
            .expect("thread"))
        })
        .expect("times");
    assert!(first.is_some() && first < last, "{first:?} {last:?}");
    let arrived = anna.arrived();
    assert_eq!(arrived.len(), 1, "one notification (FR-004): {arrived:?}");
    assert!(arrived[0].knock && arrived[0].new);

    assert!(
        ben.messages_with(&anna)
            .iter()
            .all(|m| m.delivery == Some(DeliveryState::Sent)),
        "no receipt for a request (FR-005)"
    );
    assert_eq!(outbox_rows(&anna), 0, "nothing waits to go to Ben");

    // A later knock with a newer card keeps the newer one, an older card does not replace it.
    let older_card = ben.card();
    let _second_device = ben.link();
    let newer_card = ben.card();
    let expected_newest = newer_card.clone();
    let (thread, peer_vault) = (anna.thread_with(&ben), ben.me.vault_hex.clone());
    let became = anna
        .db
        .write_blocking(move |tx| {
            let newer = store::mark_request(tx, thread, &peer_vault, &newer_card, now_ms())?;
            let older = store::mark_request(tx, thread, &peer_vault, &older_card, now_ms())?;
            Ok((newer, older))
        })
        .expect("knock again");
    assert_eq!(became, (false, false), "it was a request already (FR-004)");
    let saved_card = anna
        .db
        .read_blocking(move |r| Ok(store::request_card(r, thread)?))
        .expect("read request card");
    assert_eq!(saved_card, Some(expected_newest));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn accepting_sends_the_answer_and_the_waiting_messages_arrive_in_order() {
    let (anna, ben, _relay) = stranger_writes().await;
    ben.send(&anna, "erste");
    ben.send(&anna, "zweite");
    eventually("the request", || !list(&anna, true).is_empty()).await;

    let thread = anna.thread_with(&ben);
    let text = anna
        .db
        .read_blocking(move |r| Ok(requests::card_text(r, thread)?))
        .expect("card of the request");
    let card = format::parse(&text).expect("a card");
    assert_eq!(card.card.vault, ben.member.vault);
    let contact_id = anna.learn_card(card).await;
    anna.session.kick.notify_one();

    assert!(list(&anna, true).is_empty());
    let conversations = list(&anna, false);
    assert_eq!(conversations.len(), 1);
    assert_eq!(conversations[0].state, ConversationState::Active);
    assert_eq!(
        conversations[0].peer_contact_id.as_deref(),
        Some(contact_id.as_str())
    );

    let found = anna
        .wait_for(&ben, "Ben's messages after the answer", |m| m.len() == 2)
        .await;
    let texts: Vec<_> = found.iter().map(|m| m.text.clone()).collect();
    assert_eq!(texts, [Some("erste".into()), Some("zweite".into())]);
    ben.wait_for(&anna, "delivered", |m| {
        state_of(m, "zweite") == Some(DeliveryState::Delivered)
    })
    .await;
}
