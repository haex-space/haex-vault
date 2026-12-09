//! Cycle checks and the scope a reference may point into.

use super::*;

#[tokio::test]
async fn a_cycle_is_refused_on_save_and_a_missing_source_is_allowed_and_marked() {
    let f = fixture();
    let (source, target) = f.pair().await;
    // Pointing the source's password back at the target's closes a cycle.
    let back = f.token(&target, RefMarkKind::Password, None).await;
    let refused = f
        .update(
            &source,
            ItemPatch {
                password: Patch::Set(back),
                ..ItemPatch::default()
            },
        )
        .await;
    assert!(
        matches!(&refused, Err(HaexError::PasswordsReferenceCycle { source_item_id }) if *source_item_id == target),
        "{refused:?}"
    );
    // A reference to the same entry's own custom field is fine.
    let own_pin = f.token(&source, RefMarkKind::Extra, Some("PIN")).await;
    f.update(
        &source,
        ItemPatch {
            password: Patch::Set(own_pin),
            ..ItemPatch::default()
        },
    )
    .await
    .expect("own field");
    assert_eq!(
        f.reveal_password(&target).await.expect("reveal"),
        format!("x-{MARKER}-pin")
    );

    let missing = "00000000-0000-4000-8000-0000000000ff";
    let entry = f
        .create(ItemInput {
            title: Some("Later".to_string()),
            password: Some(format!("{{${missing}:password}}")),
            ..ItemInput::default()
        })
        .await;
    let detail = f
        .service
        .get_item(&Caller::User, entry.clone())
        .await
        .expect("get");
    assert_eq!(detail.references.password[0].status, RefStatus::Missing);
    let error = f.reveal_password(&entry).await.expect_err("missing");
    assert!(matches!(&error, HaexError::PasswordsReference { reason } if reason == "missing"));
}

#[tokio::test]
async fn a_restore_that_would_close_a_cycle_is_refused() {
    let f = fixture();
    let (source, target) = f.pair().await;
    f.update(
        &target,
        ItemPatch {
            password: Patch::Set("plain".to_string()),
            ..ItemPatch::default()
        },
    )
    .await
    .expect("plain");
    // Now the source may point at the target, which no longer points back.
    let back = f.token(&target, RefMarkKind::Password, None).await;
    f.update(
        &source,
        ItemPatch {
            password: Patch::Set(back),
            ..ItemPatch::default()
        },
    )
    .await
    .expect("back");
    let states = f
        .service
        .history_list(&Caller::User, target.clone())
        .await
        .expect("history");
    let first = states.last().expect("the first state");
    let token = f.updated_at(&target).await;
    let refused = f
        .service
        .history_restore(&Caller::User, target.clone(), first.id.clone(), token)
        .await;
    assert!(
        matches!(&refused, Err(HaexError::PasswordsReferenceCycle { .. })),
        "{refused:?}"
    );
    assert_eq!(f.reveal_password(&target).await.expect("reveal"), "plain");
}

#[tokio::test]
async fn a_caller_from_outside_cannot_point_at_an_entry_outside_its_scope() {
    let f = fixture();
    let (source, target) = f.pair().await;
    let password = f.token(&source, RefMarkKind::Password, None).await;
    let caller = Caller::Extension {
        id: "ext".to_string(),
    };
    let grants = vec![Grant::new(GrantAction::ReadWrite, Scope::tags(["dst"]))];
    let created = f
        .service
        .create_item(
            &caller,
            &grants,
            ItemInput {
                title: Some("Fremd".to_string()),
                password: Some(password.clone()),
                tags: vec!["dst".to_string()],
                ..ItemInput::default()
            },
            None,
        )
        .await;
    assert!(
        matches!(&created, Err(HaexError::PasswordsReference { reason }) if reason == "missing"),
        "{created:?}"
    );
    let token = f.updated_at(&target).await;
    let updated = f
        .service
        .update_item(
            &caller,
            &grants,
            target.clone(),
            token.clone(),
            ItemPatch {
                note: Patch::Set(password),
                ..ItemPatch::default()
            },
        )
        .await;
    assert!(
        matches!(&updated, Err(HaexError::PasswordsReference { reason }) if reason == "missing"),
        "{updated:?}"
    );
    // A change of another field is not blocked by the user's own references to the source.
    f.service
        .update_item(
            &caller,
            &grants,
            target,
            token,
            ItemPatch {
                note: Patch::Set("ok".to_string()),
                ..ItemPatch::default()
            },
        )
        .await
        .expect("other field");
}

#[tokio::test]
async fn a_user_name_with_a_reference_is_revealed_resolved() {
    let f = fixture();
    let (_source, target) = f.pair().await;
    let revealed = f
        .service
        .reveal(&Caller::User, target, SecretField::Username)
        .await
        .expect("reveal");
    assert_eq!(revealed.value.as_str(), "anna");
}
