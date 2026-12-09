//! How single fields, haex addresses and older cards are merged.

use super::*;

#[tokio::test]
async fn empty_single_fields_fill_and_filled_ones_are_kept_unless_updated() {
    let vault = test_vault();
    let id = anna(&vault).await;
    let mut shared = envelope(vec![], None);
    shared.head.organization = Some("Beck GmbH".to_owned());
    let share = text(&shared);
    let after = read_in(&vault, &share, &id, vec![]).await.expect("read in");
    assert_eq!(
        after.head.organization.as_deref(),
        Some("Beck GmbH"),
        "the empty field fills"
    );
    assert_eq!(
        after.head.family_name.as_deref(),
        Some("Beck"),
        "Krüger does not replace Beck"
    );

    let preview = preview_into(&vault, &share, &id).await;
    let family = preview
        .items
        .iter()
        .find(|item| {
            item.item
                == ContactShareItemKind::NamePart {
                    field: "family".to_owned(),
                }
        })
        .expect("family")
        .id;
    let changed = read_in(
        &vault,
        &share,
        &id,
        vec![decision(family, Choice::Update, None)],
    )
    .await
    .expect("update");
    assert_eq!(changed.head.family_name.as_deref(), Some("Krüger"));
    assert_eq!(
        changed.head.given_name.as_deref(),
        Some("Anna"),
        "Ben does not replace Anna"
    );
}

#[tokio::test]
async fn haex_addresses_are_added_next_to_the_old_ones_and_skip_leaves_them() {
    let vault = test_vault();
    let first = card(&BEN, &[1], &["wss://one.example.org"], 1_760_000_000);
    let id = vault
        .service
        .accept_defaults(text(&envelope(vec![], Some(&first))), None)
        .await
        .expect("accept")
        .id;
    assert_eq!(card_rows(&vault), 1);

    let second = card(&BEN, &[3], &["wss://two.example.org"], 1_760_000_100);
    let share = text(&envelope(vec![], Some(&second)));
    let preview = preview_into(&vault, &share, &id).await;
    let haex = preview
        .items
        .iter()
        .find(|item| item.item == ContactShareItemKind::HaexAddresses)
        .expect("HaexVault")
        .id;
    let skipped = read_in(
        &vault,
        &share,
        &id,
        vec![decision(haex, Choice::Skip, None)],
    )
    .await
    .expect("skip");
    assert_eq!(card_rows(&vault), 1);
    assert_eq!(skipped.card.expect("card").devices.len(), 1);

    let added = read_in(&vault, &share, &id, vec![]).await.expect("add");
    assert_eq!(card_rows(&vault), 2, "the old card stays");
    let shown = added.card.expect("card");
    assert_eq!(
        shown.devices.len(),
        2,
        "both devices are the contact's addresses"
    );
    assert_eq!(shown.nostr_relays.len(), 2);

    // The same share again brings nothing and adds nothing.
    read_in(&vault, &share, &id, vec![]).await.expect("again");
    assert_eq!(card_rows(&vault), 2);
}

#[tokio::test]
async fn an_older_card_in_a_share_only_adds_what_is_new() {
    let vault = test_vault();
    let newer = card(&BEN, &[1], &[], 1_760_000_100);
    let id = vault
        .service
        .accept_defaults(text(&envelope(vec![], Some(&newer))), None)
        .await
        .expect("accept")
        .id;
    let older = card(&BEN, &[1], &[], 1_760_000_000);
    let share = text(&envelope(vec![], Some(&older)));
    read_in(&vault, &share, &id, vec![]).await.expect("read in");
    assert_eq!(
        card_rows(&vault),
        1,
        "an older card with no new address changes nothing"
    );
}
