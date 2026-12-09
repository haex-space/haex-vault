//! When an old card text is replaced and how updates pointing at another contact's value fail.

use super::*;

#[tokio::test]
async fn replace_works_only_for_an_old_card_text_and_removes_only_that_vaults_older_cards() {
    let vault = test_vault();
    let first = card(&BEN, &[1], &[], 1_760_000_000);
    let id = vault
        .service
        .accept_defaults(first.text(), None)
        .await
        .expect("accept")
        .id;
    let other = card(&MARA, &[2], &[], 1_760_000_000);
    vault
        .service
        .accept_defaults(other.text(), None)
        .await
        .expect("accept");
    assert_eq!(card_rows(&vault), 2);

    // In a share there is no replace.
    let newer = card(&BEN, &[5], &[], 1_760_000_200);
    let share = text(&envelope(vec![], Some(&newer)));
    let preview = preview_into(&vault, &share, &id).await;
    let haex = preview
        .items
        .iter()
        .find(|item| item.item == ContactShareItemKind::HaexAddresses)
        .expect("HaexVault")
        .id;
    assert!(!preview
        .items
        .iter()
        .find(|item| item.id == haex)
        .expect("HaexVault")
        .choices
        .contains(&Choice::Replace));
    assert!(matches!(
        read_in(
            &vault,
            &share,
            &id,
            vec![decision(haex, Choice::Replace, None)]
        )
        .await,
        Err(HaexError::ShareInvalid { .. })
    ));

    // An old card text replaces, when it is newer.
    let legacy = newer.text();
    let preview = preview_into(&vault, &legacy, &id).await;
    let haex = preview
        .items
        .iter()
        .find(|item| item.item == ContactShareItemKind::HaexAddresses)
        .expect("HaexVault")
        .id;
    let after = read_in(
        &vault,
        &legacy,
        &id,
        vec![decision(haex, Choice::Replace, None)],
    )
    .await
    .expect("replace");
    assert_eq!(card_rows(&vault), 2, "Ben's old card went, Mara's stays");
    assert_eq!(after.card.expect("card").devices.len(), 1);

    // An older old-card text is refused.
    let stale = card(&BEN, &[6], &[], 1_760_000_050).text();
    let preview = preview_into(&vault, &stale, &id).await;
    let haex = preview
        .items
        .iter()
        .find(|item| item.item == ContactShareItemKind::HaexAddresses)
        .expect("HaexVault")
        .id;
    assert!(matches!(
        read_in(
            &vault,
            &stale,
            &id,
            vec![decision(haex, Choice::Replace, None)]
        )
        .await,
        Err(HaexError::ShareInvalid { .. })
    ));
    assert_eq!(card_rows(&vault), 2);
}

#[tokio::test]
async fn an_update_pointing_at_another_contacts_value_fails_and_writes_nothing() {
    let vault = test_vault();
    let id = vault
        .service
        .create(
            &Caller::User,
            &[],
            person(
                "Anna",
                "Beck",
                vec![input("email", "work", "anna@example.org")],
            ),
        )
        .await
        .expect("create")
        .id;
    let other = vault
        .service
        .create(
            &Caller::User,
            &[],
            person(
                "Bodo",
                "Frei",
                vec![input("email", "work", "bodo@example.org")],
            ),
        )
        .await
        .expect("create");
    let share = text(&envelope(
        vec![value("email", "home", "new@example.org")],
        None,
    ));
    let preview = preview_into(&vault, &share, &id).await;
    let item = preview
        .items
        .iter()
        .find(|item| item.value == "new@example.org")
        .expect("item")
        .id;
    let before = contact(&vault, &id).await;
    let refused = read_in(
        &vault,
        &share,
        &id,
        vec![decision(item, Choice::Update, Some(&other.values[0].id))],
    )
    .await;
    assert!(matches!(refused, Err(HaexError::ShareInvalid { .. })));
    assert_eq!(contact(&vault, &id).await, before);
    assert_eq!(
        contact(&vault, &other.id).await.values[0].value,
        "bodo@example.org"
    );
}
