//! How switching requests of strangers off affects new and open requests here and on the other device.

use super::*;

/// Quickstart Q4: with requests of strangers off, Ben's message leaves no conversation, no
/// session, no notice and no notification; Clara, a contact, still reaches Anna.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_requests_off_a_stranger_leaves_nothing_and_a_contact_still_arrives() {
    let (_relay, url) = mock_relay().await;
    let anna = ChatDevice::genesis(std::slice::from_ref(&url));
    let ben = ChatDevice::genesis(std::slice::from_ref(&url));
    let clara = ChatDevice::genesis(&[url]);
    ben.learn(&anna).await;
    clara.learn(&anna).await;
    anna.learn(&clara).await;
    switch_off(&anna);
    anna.start().await;
    ben.start().await;
    clara.start().await;

    ben.send(&anna, "Hallo, wir kennen uns vom Markt");
    clara.send(&anna, "Hallo Anna");
    anna.wait_for(&clara, "Clara's message", |m| !m.is_empty())
        .await;
    eventually("Ben's message taken by the Nostr-Relay", || {
        ben.messages_with(&anna)
            .iter()
            .all(|m| m.delivery == Some(DeliveryState::Sent))
    })
    .await;
    tokio::time::sleep(Duration::from_secs(3)).await;

    assert!(list(&anna, true).is_empty(), "no request");
    let ben_vault = ben.me.vault_hex.clone();
    assert_eq!(
        count(
            &anna,
            "SELECT COUNT(*) FROM chat_threads WHERE peer_vault = ?1",
            ben_vault.clone()
        ),
        0,
        "no conversation"
    );
    assert_eq!(
        count(
            &anna,
            "SELECT COUNT(*) FROM chat_ratchet_sessions_no_sync WHERE peer_device = ?1",
            ben.me.device_hex()
        ),
        0,
        "no session (research R3)"
    );
    assert_eq!(
        count(
            &anna,
            "SELECT COUNT(*) FROM chat_gate_notices_no_sync WHERE peer_vault = ?1",
            ben_vault
        ),
        0,
        "no notice"
    );
    assert_eq!(
        count(
            &anna,
            "SELECT COUNT(*) FROM chat_outbox_no_sync WHERE thread_id = ?1",
            anna.thread_with(&ben).to_string()
        ),
        0,
        "nothing goes to Ben"
    );
    let arrived = anna.arrived();
    assert!(
        arrived
            .iter()
            .all(|one| !one.knock && one.peer == clara.me.vault_hex),
        "only Clara's message notifies: {arrived:?}"
    );
    assert_eq!(rows_from(&anna, &ben), (0, 0));
}

/// Quickstart Q4: switching requests off removes the open ones without block or notice, on this
/// device and on the other own device once the switch arrives through the sync, also a request
/// that only the other device had.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switching_requests_off_removes_them_here_and_where_the_switch_arrives() {
    let anna = ChatDevice::genesis(&[]);
    let phone = anna.link();
    let laptop = anna.link();
    let (ben, dave) = (ChatDevice::genesis(&[]), ChatDevice::genesis(&[]));
    knock(&anna, &ben);
    knock(&phone, &dave);
    let (changes, received) = broadcast::channel(16);
    let token = CancellationToken::new();
    tokio::spawn(requests::follow_switch(
        phone.db.clone(),
        received,
        token.clone(),
    ));

    switch_off(&anna);
    let removed = anna
        .db
        .write_blocking(|tx| Ok(requests::remove_when_off(tx)?))
        .expect("remove");
    assert_eq!(removed, 1);
    assert!(list(&anna, true).is_empty());
    let vault = ben.member.vault;
    let blocked = anna
        .db
        .read_blocking(move |r| Ok(received::is_blocked(r, &vault)?))
        .expect("blocked");
    assert!(!blocked, "no block");
    assert_eq!(
        count(
            &anna,
            "SELECT COUNT(*) FROM chat_gate_notices_no_sync WHERE peer_vault = ?1",
            ben.me.vault_hex.clone()
        ),
        0,
        "no notice"
    );
    assert_eq!(list(&phone, true).len(), 1, "Dave's request is only here");

    phone.member.device.pull_from(&anna.member.device);
    changes
        .send(Arc::new(vec!["preferences".to_owned()]))
        .expect("a listener");
    eventually("the phone's requests removed", || {
        list(&phone, true).is_empty()
    })
    .await;

    let clara = ChatDevice::genesis(&[]);
    knock(&laptop, &clara);
    phone.member.device.pull_from(&laptop.member.device);
    assert_eq!(list(&phone, true).len(), 1, "a request synced after off");
    changes
        .send(Arc::new(vec!["chat_threads".to_owned()]))
        .expect("a listener");
    eventually("the late request removed", || list(&phone, true).is_empty()).await;

    let thread_id = phone.thread_with(&clara);
    assert!(list(&phone, false).is_empty());
    let peer = clara.me.vault_hex.clone();
    let inserted_by = phone.me.device_uuid.clone();
    phone
        .db
        .write_blocking(move |tx| {
            insert_message(
                tx,
                &MessageRow {
                    id: uuid::Uuid::new_v4(),
                    thread_id,
                    event_id: "accepted-earlier",
                    sender_vault: &peer,
                    sender_device: "earlier-device",
                    text: "Verlauf von einem anderen Gerät",
                    sent_at: 10,
                    received_at: 10,
                    inserted_by: &inserted_by,
                },
            )?;
            Ok(())
        })
        .expect("accepted history arrives later");
    let conversations = list(&phone, false);
    let restored = conversations.first().expect("the history is visible");
    assert_eq!(restored.id, thread_id.to_string());
    assert_eq!(
        restored.last_text.as_deref(),
        Some("Verlauf von einem anderen Gerät")
    );
    token.cancel();
}
