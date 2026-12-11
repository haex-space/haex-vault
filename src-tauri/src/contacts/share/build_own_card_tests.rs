//! How the own card, its devices, relays and values are shared, including a linked device.

use super::*;

#[tokio::test]
async fn the_own_card_carries_only_the_chosen_devices_and_relays() {
    let vault = card_vault();
    let own = crate::contacts::ids::SELF_CONTACT_ID;
    let options = options_of(&vault, own).await;
    let ContactShareHaex::Own {
        can_sign,
        devices,
        relays,
        ..
    } = &options.haex
    else {
        panic!("the own contact offers the own addresses");
    };
    assert!(*can_sign);
    assert_eq!(devices.len(), 1);
    assert!(!relays.is_empty());

    let with_all = read(
        &share(&vault, own, everything(&options))
            .await
            .expect("share"),
    );
    let card = with_all.card.expect("a card").card;
    assert_eq!(card.devices.len(), 1);
    assert_eq!(card.nostr_relays, *relays);
    assert!(card.values.is_empty());

    let identity_only = ContactShareSelection {
        haex: ContactShareHaexChoice::Own {
            devices: vec![],
            relays: vec![],
            iroh_relays: vec![],
        },
        ..nothing()
    };
    let card = read(&share(&vault, own, identity_only).await.expect("share"))
        .card
        .expect("the identity goes along")
        .card;
    assert!(card.devices.is_empty() && card.nostr_relays.is_empty());

    let one_relay = ContactShareSelection {
        haex: ContactShareHaexChoice::Own {
            devices: vec![],
            relays: vec![relays[0].clone()],
            iroh_relays: vec![],
        },
        ..nothing()
    };
    let card = read(&share(&vault, own, one_relay).await.expect("share"))
        .card
        .expect("a card")
        .card;
    assert_eq!(card.nostr_relays, [relays[0].clone()]);
}

#[tokio::test]
async fn sharing_own_card_keeps_the_stored_card_newer_for_later_chat_messages() {
    let vault = card_vault();
    let own = crate::contacts::ids::SELF_CONTACT_ID;
    let options = options_of(&vault, own).await;
    let shared = read(
        &share(&vault, own, everything(&options))
            .await
            .expect("share"),
    )
    .card
    .expect("the share carries a card")
    .card;
    let stored = vault
        .db
        .read_blocking(|q| own_card::stored(q).map_err(haex_crdt::Error::from))
        .expect("read")
        .expect("a stored own card");

    assert!(
        stored.card.issued_at > shared.issued_at,
        "later chat rumors carry a card newer than the one just shared"
    );
}

#[tokio::test]
async fn the_own_contact_without_a_name_shares_the_npub_as_its_name() {
    let vault = card_vault();
    let own = crate::contacts::ids::SELF_CONTACT_ID;
    let options = options_of(&vault, own).await;
    assert!(options.name.starts_with("npub1"), "{}", options.name);
    assert!(options.can_share);
    let read = read(
        &share(&vault, own, everything(&options))
            .await
            .expect("share"),
    );
    assert_eq!(read.envelope.name, options.name);

    vault
        .service
        .update(
            &Caller::User,
            &[],
            own,
            ContactPatch {
                given_name: Patch::Set("Martin".to_owned()),
                ..ContactPatch::default()
            },
        )
        .await
        .expect("name");
    assert_eq!(options_of(&vault, own).await.name, "Martin");
}

#[tokio::test]
async fn the_own_haex_values_are_never_rows() {
    let vault = card_vault();
    let own = crate::contacts::ids::SELF_CONTACT_ID;
    vault
        .service
        .update(
            &Caller::User,
            &[],
            own,
            ContactPatch {
                values: Some(ValuesPatch {
                    upsert: vec![
                        ValueUpsert {
                            id: None,
                            kind: "haex_nostr_relay".to_owned(),
                            label: "other".to_owned(),
                            value: "wss://typed.example.org".to_owned(),
                            position: None,
                        },
                        ValueUpsert {
                            id: None,
                            kind: "email".to_owned(),
                            label: "home".to_owned(),
                            value: "me@example.org".to_owned(),
                            position: None,
                        },
                    ],
                    remove: vec![],
                }),
                ..ContactPatch::default()
            },
        )
        .await
        .expect("values");
    let rows = options_of(&vault, own).await.rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, "email");
}

#[test]
fn a_linked_device_shares_without_a_card_and_says_so() {
    let main = Member::genesis();
    let linked = Member::join(&main);
    let own = crate::contacts::ids::SELF_CONTACT_ID;
    let options = crate::storage::query::read(linked.device.db(), |r| {
        options(r, own).map_err(haex_crdt::Error::from)
    })
    .expect("options");
    let ContactShareHaex::Own {
        can_sign, devices, ..
    } = &options.haex
    else {
        panic!("the own addresses are offered");
    };
    assert!(!can_sign);
    assert!(devices.is_empty());

    let selection = ContactShareSelection {
        haex: ContactShareHaexChoice::Own {
            devices: vec![],
            relays: vec![],
            iroh_relays: vec![],
        },
        ..nothing()
    };
    let output = crate::storage::query::read(linked.device.db(), |r| {
        build(r, own, &selection).map_err(haex_crdt::Error::from)
    })
    .expect("a share without a card");
    assert!(decode(&output.link, &READER).expect("valid").card.is_none());
}
