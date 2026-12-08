//! How requests keep their knocks, when a peer counts as having answered and how blocked peers disappear from the list.

use super::*;
use crate::contacts::card::received;

#[tokio::test]
async fn a_request_keeps_its_first_knock_and_lists_its_latest() {
    let vault = card_vault();
    let (own, ben, _) = with_ben(&vault).await;
    let direct = open(&vault, &own, &ben, 1);
    assert_eq!(request_times(&vault, direct), (None, None));

    assert!(knock(&vault, direct, &ben, 10), "it becomes a request");
    assert_eq!(request_times(&vault, direct), (Some(10), Some(10)));
    assert!(!knock(&vault, direct, &ben, 20), "a request already");
    assert_eq!(
        request_times(&vault, direct),
        (Some(10), Some(20)),
        "the first knock stays, the latest moves"
    );

    let listed = requests(&vault, &own);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].request_last_at, Some(20));
    assert_eq!(listed[0].last_at, 20, "ordered by the latest knock");
}

#[tokio::test]
async fn the_peer_has_answered_once_it_wrote_or_a_message_was_delivered() {
    let vault = card_vault();
    let (own, ben, _) = with_ben(&vault).await;
    let direct = open(&vault, &own, &ben, 1);
    let answered = |vault: &TestVault| {
        list_all(vault, &own, ListFilter::default())
            .into_iter()
            .find(|c| c.id == direct.to_string())
            .expect("listed")
            .peer_answered
    };
    assert!(!answered(&vault), "nothing yet");

    peer_message(&vault, direct, &own, "Hallo Ben", 5);
    let recipient = ben.clone();
    vault
        .db
        .write_blocking(move |tx| {
            tx.execute(
                "INSERT INTO chat_deliveries (id, message_id, recipient_vault) \
                 SELECT ?1, id, ?2 FROM chat_peer_messages WHERE thread_id = ?3",
                params![Uuid::new_v4().to_string(), recipient, direct.to_string()],
            )?;
            Ok(())
        })
        .expect("delivery row");
    assert!(!answered(&vault), "an own message only sent is no answer");

    vault
        .db
        .write_blocking(|tx| {
            tx.execute("UPDATE chat_deliveries SET delivered_at = 6", params![])?;
            Ok(())
        })
        .expect("delivered");
    assert!(answered(&vault), "a delivered message is an answer");

    let other = card_vault();
    let (other_own, other_ben, _) = with_ben(&other).await;
    let other_direct = open(&other, &other_own, &other_ben, 1);
    peer_message(&other, other_direct, &other_ben, "Hallo", 5);
    assert!(
        list_all(&other, &other_own, ListFilter::default())[0].peer_answered,
        "a message of the peer is an answer"
    );
}

/// Spec 099 T034 (FR-015, research R15): the conversation of a blocked contact leaves the list and
/// the chat search, the list of blocked conversations has it with `peer_blocked`, and unblocking
/// brings it back without a write to the conversation.
#[tokio::test]
async fn a_blocked_peers_conversation_leaves_the_list_and_the_search_until_unblocked() {
    let vault = card_vault();
    let (own, ben, contact_id) = with_ben(&vault).await;
    let thread = open(&vault, &own, &ben, 10);
    peer_message(&vault, thread, &ben, "Treffen am Markt", 20);
    let found = |vault: &TestVault| {
        vault
            .db
            .read_blocking(|r| Ok(crate::chat::search::search(r, "Markt")?))
            .expect("search")
            .hits
            .len()
    };
    let blocked_list = |vault: &TestVault| {
        list_all(
            vault,
            &own,
            ListFilter {
                kind: None,
                requests: false,
                blocked: true,
            },
        )
    };
    assert_eq!(found(&vault), 1);
    assert!(blocked_list(&vault).is_empty());

    vault
        .service
        .block_contact(&Caller::User, contact_id)
        .await
        .expect("block");
    assert!(!list_all(&vault, &own, ListFilter::default())
        .iter()
        .any(|c| c.id == thread.to_string()));
    assert_eq!(found(&vault), 0);
    let blocked = blocked_list(&vault);
    assert_eq!(blocked.len(), 1);
    assert_eq!(blocked[0].id, thread.to_string());
    assert!(blocked[0].peer_blocked);

    vault
        .service
        .set_blocked(&Caller::User, ben, false)
        .await
        .expect("unblock");
    let back = list_all(&vault, &own, ListFilter::default());
    let entry = back
        .iter()
        .find(|c| c.id == thread.to_string())
        .expect("back in the list");
    assert!(!entry.peer_blocked);
    assert_eq!(found(&vault), 1);
}

/// Spec 099 T039: a request of a blocked vault never shows (an own device that had not seen the
/// decline yet may have made one).
#[tokio::test]
async fn a_request_of_a_blocked_vault_never_shows() {
    let vault = card_vault();
    let own = vault
        .db
        .read_blocking(|r| keys::vault_pubkey(r))
        .expect("read")
        .map(|own| hex(&own))
        .expect("vault identity");
    let ben = hex(&ben_card().card.vault);
    let thread = open(&vault, &own, &ben, 10);
    assert!(knock(&vault, thread, &ben, 20));
    assert_eq!(requests(&vault, &own).len(), 1);
    let blocked = ben.clone();
    vault
        .db
        .write_blocking(move |tx| Ok(received::block(tx, &blocked)?))
        .expect("block");
    assert!(requests(&vault, &own).is_empty());
}
