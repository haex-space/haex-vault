//! How a share creates a new contact or fills one that has no addresses.

use super::*;

#[tokio::test]
async fn a_new_contact_takes_name_parts_details_and_the_confirmed_addresses() {
    let vault = test_vault();
    let card = card(&BEN, &[1], &["wss://one.example.org"], 1_760_000_000);
    let share = text(&envelope(
        vec![value("email", "work", "ben@example.org")],
        Some(&card),
    ));
    let made = vault
        .service
        .accept_defaults(share, None)
        .await
        .expect("accept");
    assert_eq!(made.name, "Ben Krüger");
    assert_eq!(made.origin.kind, crate::contacts::model::OriginKind::Card);
    assert_eq!(
        values_of(&made),
        [("email".to_owned(), "ben@example.org".to_owned())]
    );
    assert_eq!(made.card.expect("confirmed addresses").devices.len(), 1);

    // A skipped detail is not written, and a nameless share gets a stable readable vault name.
    let vault = test_vault();
    let nameless = card_without_name();
    let made = vault
        .service
        .share_accept(
            &Caller::User,
            nameless,
            ContactShareTarget::New,
            vec![decision(0, Choice::Skip, None)],
            None,
        )
        .await
        .expect("accept");
    assert!(made.values.is_empty());
    let vault = crate::contacts::share::test_support::vault_of(&BEN);
    let expected_name = crate::contacts::share::name::name_for(
        &crate::contacts::model::Head {
            display_name: Some(crate::contacts::card::received::npub(&vault)),
            ..Default::default()
        },
        Some(vault),
    )
    .0;
    assert_eq!(made.name, expected_name);
}

#[tokio::test]
async fn a_contact_without_addresses_takes_a_share_with_a_card_and_keeps_its_data() {
    let vault = test_vault();
    let id = anna(&vault).await;
    let card = card(&BEN, &[1], &[], 1_760_000_000);
    let share = text(&envelope(vec![], Some(&card)));
    let after = read_in(&vault, &share, &id, vec![]).await.expect("read in");
    assert!(values_of(&after).contains(&("phone".to_owned(), "0170 1111".to_owned())));
    assert_eq!(after.card.expect("confirmed").devices.len(), 1);
}
