//! How rows become grants, when the agent asks, and what read, write and group grants allow.

use super::*;

#[test]
fn rows_become_grants_and_a_denied_star_takes_them_all() {
    assert!(grants_from(&[]).is_empty());
    assert_eq!(
        grants_from(&rows(&[("*", Read)])),
        [Grant::new(GrantAction::Read, Scope::All)]
    );
    assert_eq!(
        grants_from(&rows(&[("group:g1", ReadWrite)])),
        [Grant::new(
            GrantAction::ReadWrite,
            Scope::Groups(["g1".to_owned()].into())
        )]
    );
    assert!(grants_from(&rows(&[("*", Denied), ("group:g1", ReadWrite)])).is_empty());
    assert_eq!(
        grants_from(&rows(&[("*", Read), ("group:g2", Denied)])),
        [Grant::new(
            GrantAction::Read,
            Scope::all_except(["g2".to_owned()].into())
        )]
    );
}

#[test]
fn haex_asks_only_when_no_row_covers_the_call_and_never_under_a_denied_star() {
    assert!(asks(&[], GrantAction::Read));
    assert!(!asks(&rows(&[("*", Read)]), GrantAction::Read));
    assert!(asks(&rows(&[("*", Read)]), GrantAction::ReadWrite));
    assert!(!asks(&rows(&[("*", ReadWrite)]), GrantAction::ReadWrite));
    assert!(!asks(&rows(&[("*", Denied)]), GrantAction::Read));
    assert!(!asks(&rows(&[("group:g1", Read)]), GrantAction::Read));
}

#[tokio::test]
async fn without_a_grant_haex_asks_and_a_denial_is_kept_and_looks_like_nothing() {
    let vault = test_vault();
    let ben = with_ben(&vault).await;
    let (prompt, asked) = window(once(FilesAgentChoice::Deny));
    let agent = agent(&vault, prompt);
    let cancel = CancellationToken::new();

    let refused = agent.search("Ben", None, &cancel).await.unwrap_err();
    assert!(matches!(refused, HaexError::ContactsNotFound));
    let missing = agent.get("no-such-contact", &cancel).await.unwrap_err();
    let hidden = agent.get(&ben, &cancel).await.unwrap_err();
    assert_eq!(missing.to_string(), hidden.to_string(), "FR-031");
    let questions = asked.lock().unwrap().clone();
    assert_eq!(questions.len(), 1, "a kept denial asks no more");
    assert_eq!(questions[0].kind, FilesAgentQuestionKind::Contacts);
    assert_eq!(questions[0].wants, FilesAgentWant::Read);
    assert_eq!(stored(&vault), rows(&[("*", Denied)]));
}

#[tokio::test]
async fn nobody_to_ask_refuses_without_keeping_anything() {
    let vault = test_vault();
    with_ben(&vault).await;
    let (prompt, _) = window(None);
    let refused = agent(&vault, prompt)
        .search("Ben", None, &CancellationToken::new())
        .await;
    assert!(matches!(refused, Err(HaexError::ContactsNotFound)));
    assert!(stored(&vault).is_empty());
}

#[tokio::test]
async fn allowed_once_holds_for_the_call_and_asks_again() {
    let vault = test_vault();
    with_ben(&vault).await;
    let (prompt, asked) = window(once(FilesAgentChoice::Read));
    let agent = agent(&vault, prompt);
    let cancel = CancellationToken::new();
    for _ in 0..2 {
        let found = agent.search("ben", None, &cancel).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].display_name, "Ben");
    }
    assert_eq!(asked.lock().unwrap().len(), 2);
    assert!(stored(&vault).is_empty());
}

#[tokio::test]
async fn a_read_grant_reads_but_never_changes_and_a_denied_write_keeps_the_read() {
    let vault = test_vault();
    let ben = with_ben(&vault).await;
    let (prompt, asked) = window(always(FilesAgentChoice::Read));
    let agent_read = agent(&vault, prompt);
    let cancel = CancellationToken::new();
    let contact = agent_read.get(&ben, &cancel).await.unwrap();
    assert_eq!(stored(&vault), rows(&[("*", Read)]));
    assert_eq!(asked.lock().unwrap().len(), 1);

    let (prompt, asked) = window(once(FilesAgentChoice::Deny));
    let agent_write = agent(&vault, prompt);
    let refused = agent_write
        .update(&ben, renumber(&contact.values[0].id), &cancel)
        .await;
    assert!(matches!(refused, Err(HaexError::ContactsNotFound)));
    assert_eq!(asked.lock().unwrap()[0].wants, FilesAgentWant::ReadWrite);
    assert_eq!(stored(&vault), rows(&[("*", Read)]), "the read stays");
    let unchanged = agent_write.get(&ben, &cancel).await.unwrap();
    assert_eq!(unchanged.values[0].value, "0170 1111");
}

#[tokio::test]
async fn a_group_read_grant_survives_a_denied_write() {
    let vault = test_vault();
    let work = vault
        .service
        .group_save(&Caller::User, None, "Arbeit".into())
        .await
        .unwrap();
    let carla = vault
        .service
        .create(&Caller::User, &[], person("Carla", vec![work.id.clone()]))
        .await
        .unwrap();
    let group = work.id.clone();
    grant(&vault, move |contacts| {
        contacts.groups.insert(group, AccessLevel::Read);
    });

    let (prompt, asked) = window(once(FilesAgentChoice::Deny));
    let agent = agent(&vault, prompt);
    let refused = agent
        .update(
            &carla.id,
            renumber(&carla.values[0].id),
            &CancellationToken::new(),
        )
        .await;
    assert!(matches!(refused, Err(HaexError::ContactsNotFound)));
    assert_eq!(asked.lock().unwrap().len(), 1);
    let target = format!("group:{}", work.id);
    assert_eq!(stored(&vault), rows(&[(&target, Read)]));
    let readable = agent.get(&carla.id, &CancellationToken::new()).await;
    assert!(readable.is_ok(), "the group read grant must survive");
}

#[tokio::test]
async fn a_group_grant_shows_only_its_members_without_asking() {
    let vault = test_vault();
    let work = vault
        .service
        .group_save(&Caller::User, None, "Arbeit".into())
        .await
        .unwrap();
    vault
        .service
        .create(&Caller::User, &[], person("Carla", vec![work.id.clone()]))
        .await
        .unwrap();
    with_ben(&vault).await;
    let group = work.id.clone();
    grant(&vault, move |contacts| {
        contacts.groups.insert(group, AccessLevel::Read);
    });
    let (prompt, asked) = window(once(FilesAgentChoice::Deny));
    let found = agent(&vault, prompt)
        .search("", None, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        found
            .iter()
            .map(|c| c.display_name.as_str())
            .collect::<Vec<_>>(),
        ["Carla"]
    );
    assert_eq!(found[0].groups, ["Arbeit"]);
    assert!(asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn agents_never_change_groups() {
    let vault = test_vault();
    let ben = with_ben(&vault).await;
    let (prompt, _) = window(always(FilesAgentChoice::ReadWrite));
    let patch = ContactPatch {
        groups: Some(vec![]),
        ..ContactPatch::default()
    };
    let refused = agent(&vault, prompt)
        .update(&ben, patch, &CancellationToken::new())
        .await;
    assert!(matches!(refused, Err(HaexError::ContactsInvalid { .. })));
}
