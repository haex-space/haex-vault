//! How the stored card of another contact is shared, including nameless contacts, unknown value kinds and failed checks.

use super::*;

#[tokio::test]
async fn a_foreign_contact_shares_its_original_card_unchanged_and_the_row_can_be_deselected() {
    let (_ben, text) = bens_card().await;
    let mara = card_vault();
    let stored = format::parse(&text).expect("a card");
    let contact = mara
        .service
        .accept_defaults(text, None)
        .await
        .expect("accept");
    let options = options_of(&mara, &contact.id).await;
    let ContactShareHaex::Card {
        npub,
        devices,
        relays,
        ..
    } = &options.haex
    else {
        panic!("a contact with a stored card offers one row");
    };
    assert_eq!(*npub, received::npub(&stored.card.vault));
    assert_eq!(
        (*devices, *relays),
        (1, u32::try_from(stored.card.nostr_relays.len()).unwrap())
    );

    let with = read(
        &share(&mara, &contact.id, everything(&options))
            .await
            .expect("share"),
    );
    assert_eq!(
        with.envelope.card.as_deref(),
        Some(stored.bytes.as_slice()),
        "the card is the stored one, byte for byte"
    );
    assert_eq!(with.card.expect("valid").card.vault, stored.card.vault);

    let mut without = everything(&options);
    without.haex = ContactShareHaexChoice::None;
    let without = read(&share(&mara, &contact.id, without).await.expect("share"));
    assert!(without.envelope.card.is_none());
}

#[tokio::test]
async fn a_contact_without_addresses_shares_like_any_other_without_an_error() {
    let vault = test_vault();
    let id = anna(&vault).await;
    let options = options_of(&vault, &id).await;
    assert_eq!(options.haex, ContactShareHaex::None);
    let read = read(
        &share(&vault, &id, everything(&options))
            .await
            .expect("share"),
    );
    assert!(read.envelope.card.is_none());
}

#[tokio::test]
async fn a_nameless_contact_with_a_card_gets_a_readable_name() {
    let (_ben, text) = bens_card().await;
    let vault = card_vault();
    let stored = format::parse(&text).expect("a card");
    let id = vault
        .service
        .create(
            &Caller::User,
            &[],
            crate::contacts::model::ContactInput {
                values: vec![value("phone", "mobile", "0170 1234567")],
                ..Default::default()
            },
        )
        .await
        .expect("create")
        .id;
    vault
        .service
        .accept_defaults(text, Some(id.clone()))
        .await
        .expect("accept");
    let options = options_of(&vault, &id).await;
    assert!(!options.name.starts_with("npub1"));
    assert!(options.name.contains(' '));
    let read = read(
        &share(&vault, &id, everything(&options))
            .await
            .expect("share"),
    );
    assert_eq!(read.envelope.name, options.name);
}

#[tokio::test]
async fn values_of_an_unknown_kind_travel_unchanged_and_a_hand_typed_haex_address_is_a_row() {
    let vault = test_vault();
    let id = anna(&vault).await;
    let there = id.clone();
    vault
        .db
        .write_blocking(move |tx| {
            crate::contacts::store::insert_value(tx, &there, "telepathy", "weird", "think", 9)?;
            crate::contacts::store::insert_value(
                tx,
                &there,
                "haex_nostr_relay",
                "other",
                "wss://typed.example.org",
                10,
            )?;
            Ok(())
        })
        .expect("values");
    let options = options_of(&vault, &id).await;
    assert!(options.rows.iter().any(|row| row.kind == "telepathy"));
    let read = read(
        &share(&vault, &id, everything(&options))
            .await
            .expect("share"),
    );
    let values: Vec<_> = read
        .envelope
        .values
        .iter()
        .map(|v| (v.kind.as_str(), v.value.as_str()))
        .collect();
    assert!(values.contains(&("telepathy", "think")));
    assert!(values.contains(&("haex_nostr_relay", "wss://typed.example.org")));
    assert!(read.card.is_none(), "typed addresses confirm nothing");
}

#[tokio::test]
async fn a_stored_card_that_fails_its_check_is_not_offered() {
    let (_ben, text) = bens_card().await;
    let mara = card_vault();
    let contact = mara
        .service
        .accept_defaults(text, None)
        .await
        .expect("accept");
    mara.db
        .write_blocking(|tx| {
            tx.execute("UPDATE haex_contacts_cards SET vault_pubkey = 'ab'", &[])?;
            Ok(())
        })
        .expect("break the row");
    assert_eq!(
        options_of(&mara, &contact.id).await.haex,
        ContactShareHaex::None
    );
}
