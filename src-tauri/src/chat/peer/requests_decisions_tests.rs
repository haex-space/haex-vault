//! Declining a request, blocking the sender and the next message of a deleted contact.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn declining_blocks_with_the_card_and_tells_the_sender_whose_next_message_waits() {
    let (anna, ben, _relay) = stranger_writes().await;
    ben.send(&anna, "erste");
    eventually("the request", || !list(&anna, true).is_empty()).await;
    let thread = anna.thread_with(&ben);
    anna.db
        .write_blocking(move |tx| Ok(requests::answer(tx, thread, Answer::Decline, now_ms())?))
        .expect("decline");
    anna.session.kick.notify_one();

    assert!(list(&anna, true).is_empty());
    let vault = ben.member.vault;
    let (blocked, kept) = anna
        .db
        .read_blocking(move |r| {
            Ok((
                received::is_blocked(r, &vault)?,
                received::blocked_card(r, &vault)?,
            ))
        })
        .expect("blocked");
    assert!(blocked);
    assert_eq!(
        kept.map(|card| card.card.vault),
        Some(vault),
        "with its card"
    );

    ben.wait_for(&anna, "the answer", |m| {
        reason_of(m, "erste").as_deref() == Some("blocked")
    })
    .await;
    assert_eq!(
        state_of(&ben.messages_with(&anna), "erste"),
        Some(DeliveryState::Failed)
    );
    let blocked_by_peer = list(&ben, false)
        .into_iter()
        .any(|conversation| conversation.blocked_by_peer);
    assert!(blocked_by_peer, "Ben's conversation says so");

    ben.send(&anna, "zweite");
    let waiting = ben.messages_with(&anna);
    assert_eq!(reason_of(&waiting, "zweite").as_deref(), Some("blocked"));
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(anna.messages_with(&ben).is_empty(), "nothing reaches Anna");
    assert!(list(&anna, true).is_empty(), "and no new request");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deleted_contact_keeps_the_conversation_and_its_next_message_is_a_request() {
    let (anna, ben, _relay) = stranger_writes().await;
    anna.learn(&ben).await;
    ben.send(&anna, "als Kontakt");
    anna.wait_for(&ben, "the message", |m| !m.is_empty()).await;
    assert_eq!(list(&anna, false).len(), 1);

    let vault = ben.member.vault;
    anna.db
        .write_blocking(move |tx| Ok(received::delete_for_vault(tx, &vault)?))
        .expect("delete the card");
    assert_eq!(list(&anna, false).len(), 1, "the conversation stays");

    ben.send(&anna, "nach dem Löschen");
    eventually("the request", || list(&anna, true).len() == 1).await;
    let found = anna.messages_with(&ben);
    assert_eq!(
        found.len(),
        1,
        "the history is kept, the knock adds nothing"
    );
    assert_eq!(found[0].text.as_deref(), Some("als Kontakt"));

    switch_off(&anna);
    let removed = anna
        .db
        .write_blocking(|tx| Ok(requests::remove_when_off(tx)?))
        .expect("clear the request");
    assert_eq!(removed, 1);
    assert!(list(&anna, true).is_empty());
    assert_eq!(list(&anna, false).len(), 1, "the conversation stays");
    let found = anna.messages_with(&ben);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text.as_deref(), Some("als Kontakt"));
}
