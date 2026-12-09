//! What a share contains for the chosen values and which choices or foreign values are refused.

use super::*;

#[tokio::test]
async fn everything_unselected_is_absent_from_the_share() {
    let vault = test_vault();
    let id = anna(&vault).await;
    let options = options_of(&vault, &id).await;
    assert_eq!(options.rows.len(), 3);
    assert!(options.head.organization.is_some() && options.head.note.is_some());

    let email = options
        .rows
        .iter()
        .find(|row| row.kind == "email")
        .expect("email")
        .id
        .clone();
    let read = read(
        &share(
            &vault,
            &id,
            ContactShareSelection {
                values: vec![email],
                ..nothing()
            },
        )
        .await
        .expect("share"),
    );
    assert_eq!(read.envelope.name, "Anna Beck");
    assert_eq!(
        read.envelope
            .values
            .iter()
            .map(|v| v.value.as_str())
            .collect::<Vec<_>>(),
        ["anna@example.org"]
    );
    assert_eq!(read.envelope.head, Default::default());
    assert!(read.envelope.card.is_none());

    let all = super::read(
        &share(&vault, &id, everything(&options))
            .await
            .expect("share"),
    );
    assert_eq!(all.envelope.values.len(), 3);
    assert_eq!(all.envelope.head.organization.as_deref(), Some("Beck GmbH"));
    assert_eq!(
        all.envelope.head.note.as_deref(),
        Some("Kennengelernt auf der Messe")
    );
}

#[tokio::test]
async fn the_order_of_the_contact_is_kept_whatever_the_order_of_the_choice() {
    let vault = test_vault();
    let id = anna(&vault).await;
    let options = options_of(&vault, &id).await;
    let mut selection = everything(&options);
    selection.values.reverse();
    let read = read(&share(&vault, &id, selection).await.expect("share"));
    let wanted: Vec<_> = options.rows.iter().map(|row| row.value.clone()).collect();
    let got: Vec<_> = read
        .envelope
        .values
        .iter()
        .map(|v| v.value.clone())
        .collect();
    assert_eq!(got, wanted);
}

#[tokio::test]
async fn nothing_to_share_is_refused_and_options_say_so() {
    let vault = test_vault();
    // No vault identity yet, no name, no details: the own contact has nothing to give.
    let own = crate::contacts::ids::SELF_CONTACT_ID;
    let options = options_of(&vault, own).await;
    assert!(!options.can_share);
    assert!(matches!(
        share(&vault, own, everything(&options)).await,
        Err(HaexError::ShareInvalid { .. })
    ));

    // A contact known only by a number has no name; with nothing chosen there is nothing.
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
    assert!(options_of(&vault, &id).await.can_share);
    assert!(matches!(
        share(&vault, &id, nothing()).await,
        Err(HaexError::ShareInvalid { .. })
    ));
}

#[tokio::test]
async fn a_value_of_another_contact_or_a_foreign_device_is_refused() {
    let vault = card_vault();
    let mine = anna(&vault).await;
    let other = vault
        .service
        .create(
            &Caller::User,
            &[],
            person(
                "Bodo",
                "Frei",
                vec![value("phone", "mobile", "030 5550101")],
            ),
        )
        .await
        .expect("create");
    let foreign = ContactShareSelection {
        values: vec![other.values[0].id.clone()],
        ..nothing()
    };
    assert!(matches!(
        share(&vault, &mine, foreign).await,
        Err(HaexError::ShareInvalid { .. })
    ));

    let own = crate::contacts::ids::SELF_CONTACT_ID;
    let stranger = ContactShareSelection {
        haex: ContactShareHaexChoice::Own {
            devices: vec![hex(&[9; 32])],
            relays: vec![],
            iroh_relays: vec![],
        },
        ..nothing()
    };
    assert!(matches!(
        share(&vault, own, stranger).await,
        Err(HaexError::ShareInvalid { .. })
    ));
    let not_hex = ContactShareSelection {
        haex: ContactShareHaexChoice::Own {
            devices: vec!["zz".to_owned()],
            relays: vec![],
            iroh_relays: vec![],
        },
        ..nothing()
    };
    assert!(share(&vault, own, not_hex).await.is_err());
    let card_for_a_contact_without_one = ContactShareSelection {
        haex: ContactShareHaexChoice::Card,
        ..nothing()
    };
    assert!(matches!(
        share(&vault, &mine, card_for_a_contact_without_one).await,
        Err(HaexError::ShareInvalid { .. })
    ));
}
