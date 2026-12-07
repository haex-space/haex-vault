//! The one conversation list: its order, opening conversations, unread counts, request area and delivery state of the newest message.

use super::*;

#[tokio::test]
async fn agent_and_direct_conversations_share_one_list_newest_first() {
    let vault = card_vault();
    let (own, ben, contact_id) = with_ben(&vault).await;
    let old_agent = agent_thread(&vault, "Rezept", 10);
    let direct = open(&vault, &own, &ben, 20);
    let new_agent = agent_thread(&vault, "Reise", 30);

    let all = list_all(&vault, &own, ListFilter::default());
    let ids: Vec<_> = all.iter().map(|c| c.id.clone()).collect();
    assert_eq!(
        ids,
        [new_agent, direct, old_agent].map(|id| id.to_string()),
        "FR-001: newest activity first"
    );
    let entry = &all[1];
    assert_eq!(entry.kind, ConversationKind::Direct);
    assert_eq!(entry.peer_vault.as_deref(), Some(ben.as_str()));
    assert_eq!(entry.peer_contact_id.as_deref(), Some(contact_id.as_str()));
    assert_eq!(entry.peer_card_name.as_deref(), Some("Ben Becker"));
    assert_eq!(all[0].kind, ConversationKind::Agent);
    assert_eq!(all[0].title, "Reise");

    let agents = list_all(
        &vault,
        &own,
        ListFilter {
            kind: Some(ConversationKind::Agent),
            requests: false,
            blocked: false,
        },
    );
    assert_eq!(agents.len(), 2, "FR-002: filter by kind");
}

#[tokio::test]
async fn opening_a_direct_conversation_twice_gives_the_same_one() {
    let vault = card_vault();
    let (own, ben, _) = with_ben(&vault).await;
    let first = open(&vault, &own, &ben, 1);
    let second = open(&vault, &own, &ben, 2);
    assert_eq!(first, second);
    assert_eq!(
        first,
        ids::direct_thread_id(&ben, &own),
        "the same on Ben's side"
    );
    let members: i64 = vault
        .db
        .read_blocking(move |r| {
            Ok(r.query_row(
                "SELECT COUNT(*) FROM chat_members WHERE thread_id = ?1",
                params![first.to_string()],
                |row| row.get(0),
            )?
            .unwrap_or_default())
        })
        .expect("count");
    assert_eq!(members, 2);
}

#[tokio::test]
async fn a_direct_conversation_with_the_own_vault_is_refused() {
    let vault = card_vault();
    let (own, _, _) = with_ben(&vault).await;
    let own_again = own.clone();
    let result = vault
        .db
        .write_blocking(move |tx| Ok(open_direct(tx, &own, &own_again, 1)?));
    assert!(result.is_err());
}

#[tokio::test]
async fn unread_counts_only_others_messages_after_the_last_read() {
    let vault = card_vault();
    let (own, ben, _) = with_ben(&vault).await;
    let direct = open(&vault, &own, &ben, 1);
    peer_message(&vault, direct, &ben, "Hallo", 5);
    peer_message(&vault, direct, &own, "Hi", 6);
    peer_message(
        &vault,
        direct,
        &ben,
        "Kommst du heute Abend?\nIch koche.",
        7,
    );

    let entry = list_all(&vault, &own, ListFilter::default())
        .into_iter()
        .find(|c| c.id == direct.to_string())
        .expect("listed");
    assert_eq!(entry.unread, 2);
    assert_eq!(
        entry.last_text.as_deref(),
        Some("Kommst du heute Abend? Ich koche.")
    );
    assert_eq!(entry.last_at, 7);

    vault
        .db
        .write_blocking(move |tx| {
            tx.execute(
                "UPDATE chat_threads SET last_read_at = 6 WHERE id = ?1",
                params![direct.to_string()],
            )?;
            Ok(())
        })
        .expect("read up to 6");
    let entry = list_all(&vault, &own, ListFilter::default())
        .into_iter()
        .find(|c| c.id == direct.to_string())
        .expect("listed");
    assert_eq!(entry.unread, 1);
}

#[tokio::test]
async fn requests_have_their_own_area() {
    let vault = card_vault();
    let (own, ben, _) = with_ben(&vault).await;
    let direct = open(&vault, &own, &ben, 1);
    vault
        .db
        .write_blocking(move |tx| {
            tx.execute(
                "UPDATE chat_threads SET state = 'request' WHERE id = ?1",
                params![direct.to_string()],
            )?;
            Ok(())
        })
        .expect("request");
    assert!(list_all(&vault, &own, ListFilter::default()).is_empty());
    let requests = list_all(
        &vault,
        &own,
        ListFilter {
            kind: None,
            requests: true,
            blocked: false,
        },
    );
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].state, ConversationState::Request);
}

#[tokio::test]
async fn the_list_shows_how_far_the_newest_own_message_got() {
    let vault = card_vault();
    let (own, ben, _) = with_ben(&vault).await;
    let direct = open(&vault, &own, &ben, 1);
    let delivery = |vault: &TestVault| {
        list_all(vault, &own, ListFilter::default())
            .into_iter()
            .find(|c| c.id == direct.to_string())
            .expect("listed")
            .last_delivery
    };
    assert_eq!(delivery(&vault), None, "no message yet");

    peer_message(&vault, direct, &own, "Hallo Ben", 5);
    assert_eq!(
        delivery(&vault),
        Some(DeliveryState::Waiting),
        "no delivery row yet"
    );

    let recipient = ben.clone();
    vault
        .db
        .write_blocking(move |tx| {
            tx.execute(
                "INSERT INTO chat_deliveries (id, message_id, recipient_vault, sent_at) \
                 SELECT ?1, id, ?2, 6 FROM chat_peer_messages WHERE thread_id = ?3",
                params![Uuid::new_v4().to_string(), recipient, direct.to_string()],
            )?;
            Ok(())
        })
        .expect("delivery row");
    assert_eq!(delivery(&vault), Some(DeliveryState::Sent));

    vault
        .db
        .write_blocking(|tx| {
            tx.execute("UPDATE chat_deliveries SET delivered_at = 7", params![])?;
            Ok(())
        })
        .expect("delivered");
    assert_eq!(delivery(&vault), Some(DeliveryState::Delivered));

    peer_message(&vault, direct, &ben, "Hi", 8);
    assert_eq!(delivery(&vault), None, "the newest message is Ben's");
}
