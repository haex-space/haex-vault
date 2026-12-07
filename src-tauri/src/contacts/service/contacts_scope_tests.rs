//! What other callers and agents with grants can see, create and find.

use super::*;

#[tokio::test]
async fn other_callers_see_only_their_scope_and_cannot_tell_the_rest_apart() {
    let vault = test_vault();
    let work = vault
        .service
        .group_save(&Caller::User, None, "Arbeit".into())
        .await
        .expect("group");
    let mut colleague = person("Carla", "Dorn", vec![]);
    colleague.groups = vec![work.id.clone()];
    let colleague = vault
        .service
        .create(&Caller::User, &[], colleague)
        .await
        .expect("create");
    let private = vault
        .service
        .create(&Caller::User, &[], anna())
        .await
        .expect("create");

    let extension = Caller::Extension { id: "mail".into() };
    assert!(matches!(
        vault.service.list(&extension, &[]).await,
        Err(HaexError::ContactsForbidden)
    ));
    let grants = [Grant::new(
        GrantAction::Read,
        Scope::Groups([work.id.clone()].into()),
    )];
    let listed = vault.service.list(&extension, &grants).await.expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, colleague.id);
    // Outside the scope looks exactly like missing (FR-031).
    assert!(matches!(
        vault.service.get(&extension, &grants, &private.id).await,
        Err(HaexError::ContactsNotFound)
    ));
    assert!(matches!(
        vault.service.get(&extension, &grants, "no-such-id").await,
        Err(HaexError::ContactsNotFound)
    ));
    // A read grant never writes.
    assert!(matches!(
        vault
            .service
            .delete(&extension, &grants, vec![colleague.id.clone()])
            .await,
        Err(HaexError::ContactsForbidden)
    ));
}

#[tokio::test]
async fn an_agent_with_a_write_grant_creates_with_its_own_origin() {
    let vault = test_vault();
    let grants = [Grant::new(GrantAction::ReadWrite, Scope::All)];
    let contact = vault
        .service
        .create(&Caller::BuiltinAgent, &grants, anna())
        .await
        .expect("create");
    assert_eq!(contact.origin.caller, "builtin_agent");
    assert!(matches!(
        vault
            .service
            .create(&Caller::BuiltinAgent, &[], anna())
            .await,
        Err(HaexError::ContactsForbidden)
    ));
}

#[tokio::test]
async fn search_finds_only_within_the_scope() {
    let vault = test_vault();
    let work = vault
        .service
        .group_save(&Caller::User, None, "Arbeit".into())
        .await
        .expect("group");
    let mut colleague = person("Anna", "Dorn", vec![]);
    colleague.groups = vec![work.id.clone()];
    let colleague = vault
        .service
        .create(&Caller::User, &[], colleague)
        .await
        .expect("create");
    vault
        .service
        .create(&Caller::User, &[], anna())
        .await
        .expect("create");

    let found = vault
        .service
        .search(&Caller::User, &[], "anna")
        .await
        .expect("search");
    assert_eq!(found.len(), 2);
    let extension = Caller::Extension { id: "mail".into() };
    let grants = [Grant::new(
        GrantAction::Read,
        Scope::Groups([work.id.clone()].into()),
    )];
    let found = vault
        .service
        .search(&extension, &grants, "anna")
        .await
        .expect("search");
    assert_eq!(
        found.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
        [colleague.id.as_str()]
    );
    assert!(matches!(
        vault.service.search(&extension, &[], "anna").await,
        Err(HaexError::ContactsForbidden)
    ));
}
