//! References and passes arriving in any order, and links converging across devices.

use super::*;

/// Spec 036, T044: a placeholder that arrives before its source is marked missing (no panic, no
/// change of the entry) and resolves once the source arrives.
#[tokio::test]
async fn a_reference_that_arrives_before_its_source_resolves_once_the_source_is_there() {
    use haex_lib::passwords::model_references::{RefMarkKind, RefStatus};
    let laptop = Dev::new();
    let phone = Dev::new();
    let source = create(&laptop, full_item("Konto", &[])).await;
    let token = laptop
        .service
        .reference_token(&Caller::User, source.clone(), RefMarkKind::Password, None)
        .await
        .expect("token");
    // The phone writes the reference before it has the source.
    let target = create(
        &phone,
        ItemInput {
            title: Some("Zweit".to_string()),
            password: Some(token.clone()),
            ..ItemInput::default()
        },
    )
    .await;
    let detail = phone
        .service
        .get_item(&Caller::User, target.clone())
        .await
        .expect("get");
    assert_eq!(detail.references.password[0].status, RefStatus::Missing);
    let early = phone
        .service
        .reveal(&Caller::User, target.clone(), SecretField::Password)
        .await;
    assert!(early.is_err(), "a missing source is an error, not the text");

    settle(&laptop, &phone);
    assert_eq!(password_of(&phone, &target).await, format!("{MARKER}-pw"));
    assert_eq!(password_of(&laptop, &target).await, format!("{MARKER}-pw"));
    let detail = phone
        .service
        .get_item(&Caller::User, target)
        .await
        .expect("get");
    assert_eq!(detail.references.password[0].status, RefStatus::Ok);
}

#[tokio::test]
async fn a_pass_arrives_on_the_other_device_with_its_detail_row_and_codes_and_a_delete_removes_them(
) {
    let (a, b) = (Dev::new(), Dev::new());
    let id = create(&a, full_item("Concert", &["Ticket"])).await;
    make_pass(&a, &id, None);
    settle(&a, &b);
    assert_eq!(
        pass_rows(&b),
        (1, 2),
        "the detail row and both codes arrive"
    );
    assert_eq!(
        b.count("SELECT COUNT(*) FROM haex_passwords_item_details WHERE kind = 'pass'"),
        1,
        "the kind arrives"
    );

    a.service
        .trash_targets(&Caller::User, item_target(&id))
        .await
        .expect("trash");
    a.service
        .delete_permanently(&Caller::User, item_target(&id), false)
        .await
        .expect("delete");
    settle(&a, &b);
    for dev in [&a, &b] {
        assert_eq!(pass_rows(dev), (0, 0), "no pass row is left");
    }
    assert_eq!(a.markers("haex_passwords_pass_barcodes"), 2);
    assert_eq!(a.markers("haex_passwords_pass_details"), 1);
}

#[tokio::test]
async fn deleting_the_parent_on_one_device_clears_the_link_of_its_pass_on_both() {
    let (a, b) = (Dev::new(), Dev::new());
    let account = create(&a, full_item("Train account", &["Travel"])).await;
    let ticket = create(&a, full_item("Trip", &["Ticket"])).await;
    make_pass(&a, &ticket, Some(&account));
    settle(&a, &b);
    let parent_of = |dev: &Dev| -> Option<String> {
        dev.db()
            .with_connection(|c| {
                Ok(c.query_row(
                    "SELECT parent_id FROM haex_passwords_pass_details WHERE item_id = ?1",
                    params![ticket],
                    |r| r.get(0),
                )?)
            })
            .expect("parent")
    };
    assert_eq!(parent_of(&b).as_deref(), Some(account.as_str()));

    a.service
        .trash_targets(&Caller::User, item_target(&account))
        .await
        .expect("trash the parent");
    settle(&a, &b);
    assert_eq!(
        parent_of(&b).as_deref(),
        Some(account.as_str()),
        "trashing the parent changes nothing in the pass"
    );
    a.service
        .delete_permanently(&Caller::User, item_target(&account), false)
        .await
        .expect("delete the parent");
    settle(&a, &b);
    for dev in [&a, &b] {
        assert_eq!(parent_of(dev), None, "the link is cleared, the pass stays");
        assert_eq!(pass_rows(dev), (1, 2));
    }
}

#[tokio::test]
async fn two_devices_linking_in_opposite_directions_converge_with_both_passes_intact() {
    let (a, b) = (Dev::new(), Dev::new());
    let first = pass_through_service(&a, "first").await;
    let second = pass_through_service(&a, "second").await;
    settle(&a, &b);

    // Each device checks its own state, so both links are accepted; together they are a loop.
    link(&a, &first, &second).await;
    link(&b, &second, &first).await;
    settle(&a, &b);

    for dev in [&a, &b] {
        assert_eq!(pass_rows(dev), (2, 2), "both passes keep their rows");
        assert_eq!(parent_of(dev, &first).as_deref(), Some(second.as_str()));
        assert_eq!(parent_of(dev, &second).as_deref(), Some(first.as_str()));
    }

    // The loop is repaired by clearing one link, and that arrives on the other device too.
    let token = a
        .service
        .get_item(&Caller::User, first.clone())
        .await
        .expect("get")
        .header
        .updated_at
        .expect("token");
    a.service
        .pass_set_parent(&Caller::User, first.clone(), token, None)
        .await
        .expect("clear");
    settle(&a, &b);
    let cleared: Option<String> = b
        .db()
        .with_connection(|c| {
            Ok(c.query_row(
                "SELECT parent_id FROM haex_passwords_pass_details WHERE item_id = ?1",
                params![first],
                |r| r.get(0),
            )?)
        })
        .expect("parent");
    assert_eq!(cleared, None);
}

#[tokio::test]
async fn a_link_set_before_its_parent_reaches_the_device_holds_and_resolves_when_it_arrives() {
    let (a, b) = (Dev::new(), Dev::new());
    // One pass on each device, not synced: neither device has the pass its link will name.
    let first = pass_through_service(&a, "first").await;
    let second = pass_through_service(&b, "second").await;
    assert_eq!(pass_rows(&a), (1, 1));
    assert_eq!(pass_rows(&b), (1, 1));

    link(&a, &first, &second).await;
    link(&b, &second, &first).await;
    assert_eq!(parent_of(&a, &first).as_deref(), Some(second.as_str()));
    assert_eq!(parent_of(&b, &second).as_deref(), Some(first.as_str()));
    assert_eq!(parent_of(&a, &second), None, "the parent is not on a yet");

    settle(&a, &b);
    for dev in [&a, &b] {
        assert_eq!(pass_rows(dev), (2, 2), "both passes arrived");
        assert_eq!(parent_of(dev, &first).as_deref(), Some(second.as_str()));
        assert_eq!(parent_of(dev, &second).as_deref(), Some(first.as_str()));
    }
}
