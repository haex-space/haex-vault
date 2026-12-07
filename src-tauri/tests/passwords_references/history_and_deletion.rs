//! References in history states and when a source is deleted.

use super::*;

#[tokio::test]
async fn the_history_keeps_the_placeholder_and_a_restore_brings_it_back() {
    let f = fixture();
    let (source, target) = f.pair().await;
    let placeholder = f.token(&source, RefMarkKind::Username, None).await;
    f.update(
        &target,
        ItemPatch {
            username: Patch::Set("someone".to_string()),
            ..ItemPatch::default()
        },
    )
    .await
    .expect("update");
    let states = f
        .service
        .history_list(&Caller::User, target.clone())
        .await
        .expect("history");
    let first = states.last().expect("the first state");
    let view = f
        .service
        .history_get(&Caller::User, first.id.clone())
        .await
        .expect("state");
    assert_eq!(view.username.as_deref(), Some(placeholder.as_str()));
    let token = f.updated_at(&target).await;
    f.service
        .history_restore(&Caller::User, target.clone(), first.id.clone(), token)
        .await
        .expect("restore");
    let detail = f
        .service
        .get_item(&Caller::User, target)
        .await
        .expect("get");
    assert_eq!(
        detail.header.username.as_deref(),
        Some(placeholder.as_str())
    );
    assert_eq!(detail.references.username[0].status, RefStatus::Ok);
}

#[tokio::test]
async fn deleting_a_source_for_good_can_turn_references_into_own_values() {
    let f = fixture();
    let (source, target) = f.pair().await;
    let usage = f
        .service
        .reference_usage(&Caller::User, vec![source.clone()])
        .await
        .expect("usage");
    assert_eq!(usage[0].target_items, 1);
    let before = f
        .service
        .history_list(&Caller::User, target.clone())
        .await
        .expect("history")
        .len();
    let to_delete = vec![Target {
        kind: TargetKind::Item,
        id: source.clone(),
    }];
    f.service
        .trash_targets(&Caller::User, to_delete.clone())
        .await
        .expect("trash");
    f.service
        .delete_permanently(&Caller::User, to_delete, true)
        .await
        .expect("delete");
    let detail = f
        .service
        .get_item(&Caller::User, target.clone())
        .await
        .expect("get");
    assert_eq!(detail.header.username.as_deref(), Some("anna"));
    assert!(detail.references.password.is_empty());
    assert_eq!(
        f.reveal_password(&target).await.expect("reveal"),
        format!("x-{MARKER}-password")
    );
    let after = f
        .service
        .history_list(&Caller::User, target)
        .await
        .expect("history")
        .len();
    assert_eq!(
        after,
        before + 1,
        "the inlined values are a state of their own"
    );
}

#[tokio::test]
async fn without_inlining_a_deleted_source_is_an_error_never_the_placeholder() {
    let f = fixture();
    let (source, target) = f.pair().await;
    let to_delete = vec![Target {
        kind: TargetKind::Item,
        id: source,
    }];
    f.service
        .trash_targets(&Caller::User, to_delete.clone())
        .await
        .expect("trash");
    f.service
        .delete_permanently(&Caller::User, to_delete, false)
        .await
        .expect("delete");
    let error = f.reveal_password(&target).await.expect_err("missing");
    assert!(matches!(&error, HaexError::PasswordsReference { reason } if reason == "missing"));
    let copied = f
        .service
        .copy_value(&Caller::User, target, CopyField::Password)
        .await;
    assert!(copied.is_err(), "the placeholder is never copied");
    for text in [error.to_string(), format!("{error:?}")] {
        assert!(!text.contains(MARKER), "{text}");
        assert!(!text.contains("{$"), "{text}");
    }
}
