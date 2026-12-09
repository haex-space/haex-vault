//! The shares that are refused or stale and the identities that cannot take a share.

use super::*;

#[tokio::test]
async fn a_choice_the_item_does_not_offer_refuses_the_share() {
    let vault = test_vault();
    let id = anna(&vault).await;
    let share = text(&envelope(vec![value("phone", "mobile", "0170 1111")], None));
    // The number is there already: nothing to choose.
    let preview = preview_into(&vault, &share, &id).await;
    let item = preview
        .items
        .iter()
        .find(|item| item.value == "0170 1111")
        .expect("item")
        .id;
    assert!(matches!(
        read_in(&vault, &share, &id, vec![decision(item, Choice::Add, None)]).await,
        Err(HaexError::ShareInvalid { .. })
    ));
    assert!(matches!(
        read_in(&vault, &share, &id, vec![decision(99, Choice::Skip, None)]).await,
        Err(HaexError::ShareInvalid { .. })
    ));
    assert!(matches!(
        read_in(
            &vault,
            &share,
            &id,
            vec![
                decision(item, Choice::Skip, None),
                decision(item, Choice::Skip, None)
            ]
        )
        .await,
        Err(HaexError::ShareInvalid { .. })
    ));
}

#[tokio::test]
async fn a_changed_target_returns_stale_and_writes_nothing() {
    let vault = test_vault();
    let id = anna(&vault).await;
    let share = text(&envelope(
        vec![value("email", "work", "anna@example.org")],
        None,
    ));
    let target = ContactShareTarget::Contact { id: id.clone() };
    let seen = vault
        .service
        .share_preview(&Caller::User, share.clone(), Some(target.clone()))
        .await
        .expect("preview");
    vault
        .service
        .update(
            &Caller::User,
            &[],
            &id,
            ContactPatch {
                values: Some(ValuesPatch {
                    upsert: vec![ValueUpsert {
                        id: None,
                        kind: "phone".to_owned(),
                        label: "home".to_owned(),
                        value: "030 5550101".to_owned(),
                        position: None,
                    }],
                    remove: vec![],
                }),
                ..Default::default()
            },
        )
        .await
        .expect("a change after the preview");
    let before = contact(&vault, &id).await;
    let stale = vault
        .service
        .share_accept(
            &Caller::User,
            share.clone(),
            target.clone(),
            vec![],
            seen.target_revision,
        )
        .await;
    assert!(matches!(stale, Err(HaexError::SharePreviewStale)));
    assert_eq!(contact(&vault, &id).await, before);

    // Without a revision an existing target is stale too; a fresh preview works.
    let none = vault
        .service
        .share_accept(&Caller::User, share.clone(), target, vec![], None)
        .await;
    assert!(matches!(none, Err(HaexError::SharePreviewStale)));
    read_in(&vault, &share, &id, vec![])
        .await
        .expect("with a fresh preview");
}

#[tokio::test]
async fn a_broken_card_the_own_vault_and_a_blocked_vault_stop_the_whole_share() {
    let vault = card_vault();
    let good = card(&BEN, &[1], &[], 1_760_000_000);
    let mut broken = envelope(vec![value("email", "work", "ben@example.org")], Some(&good));
    let bytes = broken.card.as_mut().expect("a card");
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    let rows_before = vault
        .service
        .list(&Caller::User, &[])
        .await
        .expect("list")
        .len();
    assert!(matches!(
        vault.service.accept_defaults(text(&broken), None).await,
        Err(HaexError::CardInvalid { .. })
    ));

    let own = vault
        .db
        .read_blocking(|q| {
            crate::contacts::card::own_card::build_for_share(q, &[], &[], &[])
                .map_err(haex_crdt::Error::from)
        })
        .expect("build")
        .expect("a card");
    assert!(matches!(
        vault
            .service
            .accept_defaults(text(&envelope(vec![], Some(&own))), None)
            .await,
        Err(HaexError::CardOwn)
    ));

    vault
        .service
        .set_blocked(
            &Caller::User,
            crate::sync::keys::hex(&good.card.vault),
            true,
        )
        .await
        .expect("block");
    assert!(matches!(
        vault
            .service
            .accept_defaults(
                text(&envelope(
                    vec![value("email", "work", "ben@example.org")],
                    Some(&good)
                )),
                None
            )
            .await,
        Err(HaexError::ShareInvalid { .. })
    ));
    assert_eq!(
        vault
            .service
            .list(&Caller::User, &[])
            .await
            .expect("list")
            .len(),
        rows_before,
        "nothing was written"
    );
}

#[tokio::test]
async fn the_own_contact_and_a_mismatching_identity_cannot_take_a_share() {
    let vault = test_vault();
    let own = crate::contacts::ids::SELF_CONTACT_ID;
    let share = text(&envelope(
        vec![value("email", "work", "ben@example.org")],
        None,
    ));
    assert!(matches!(
        vault
            .service
            .share_accept(
                &Caller::User,
                share,
                ContactShareTarget::Contact { id: own.to_owned() },
                vec![],
                None
            )
            .await,
        Err(HaexError::ShareInvalid { .. })
    ));

    let mara = vault
        .service
        .accept_defaults(
            text(&envelope(
                vec![],
                Some(&card(&MARA, &[2], &[], 1_760_000_000)),
            )),
            None,
        )
        .await
        .expect("accept")
        .id;
    let ben_share = text(&envelope(
        vec![value("email", "work", "ben@example.org")],
        Some(&card(&BEN, &[1], &[], 1_760_000_000)),
    ));
    let before = contact(&vault, &mara).await;
    assert!(matches!(
        read_in(&vault, &ben_share, &mara, vec![]).await,
        Err(HaexError::ShareInvalid { .. })
    ));
    assert_eq!(
        contact(&vault, &mara).await,
        before,
        "its vault identity stays"
    );

    // A new contact takes it instead.
    let new = vault
        .service
        .accept_defaults(ben_share, None)
        .await
        .expect("new contact");
    assert_ne!(new.id, mara);
}
