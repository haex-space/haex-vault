//! Parent rules of a pass and who may reach the pass functions.

use super::*;

#[tokio::test]
async fn a_pass_cannot_be_its_own_parent_or_the_parent_of_its_parent() {
    let (_dir, _db, service) = setup();
    let a = service
        .pass_create(&Caller::User, concert(), None)
        .await
        .expect("a");
    let b = service
        .pass_create(
            &Caller::User,
            PassInput {
                parent_id: Some(a.header.id.clone()),
                ..PassInput::default()
            },
            None,
        )
        .await
        .expect("b under a");
    assert_eq!(b.header.parent_id.as_deref(), Some(a.header.id.as_str()));

    let under = |parent: &str| PassPatch {
        parent_id: Patch::Set(parent.to_owned()),
        ..PassPatch::default()
    };
    let own = service
        .pass_update(
            &Caller::User,
            a.header.id.clone(),
            token(&a),
            under(&a.header.id),
        )
        .await;
    assert_eq!(refusal(&own), Some("parent_loop"), "{own:?}");
    let child = service
        .pass_update(
            &Caller::User,
            a.header.id.clone(),
            token(&a),
            under(&b.header.id),
        )
        .await;
    assert_eq!(refusal(&child), Some("parent_loop"), "{child:?}");

    // A parent that is not in the vault yet is allowed: the link is soft.
    let soft = service
        .pass_update(
            &Caller::User,
            a.header.id.clone(),
            token(&a),
            under("not-synced-yet"),
        )
        .await
        .expect("a soft link");
    assert_eq!(soft.header.parent_id.as_deref(), Some("not-synced-yet"));
}

#[tokio::test]
async fn only_the_user_reaches_the_pass_functions() {
    let (_dir, _db, service) = setup();
    let agent = Caller::ExternalAgent {
        id: "agent".to_owned(),
    };
    assert!(service.pass_create(&agent, concert(), None).await.is_err());
    let pass = service
        .pass_create(&Caller::User, concert(), None)
        .await
        .expect("pass");
    assert!(service
        .pass_codes(&agent, pass.header.id.clone())
        .await
        .is_err());
    assert!(service
        .pass_code_svg(&agent, pass.header.id, "x".to_owned())
        .await
        .is_err());
}
