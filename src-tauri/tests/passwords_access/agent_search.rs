//! What the built-in and external agents see and search.

use super::*;

#[tokio::test]
async fn the_built_in_agent_sees_titles_tags_and_folders_only_and_nothing_else() {
    let f = fixture();
    let seeded = seed(&f).await;
    let grants = [Grant::new(GrantAction::ReadWrite, Scope::All)];
    let Headers::Agent(list) = f
        .service
        .list_headers(&Caller::BuiltinAgent, &grants)
        .await
        .expect("agent list")
    else {
        panic!("expected agent headers");
    };
    assert_eq!(list.len(), 4);
    let json = serde_json::to_string(&list).expect("json");
    for hidden in ["user-of-", "example.invalid", MARKER, "JBSWY"] {
        assert!(!json.contains(hidden), "{hidden} in {json}");
    }
    let both = list.iter().find(|h| h.id == seeded.both).expect("listed");
    assert_eq!(both.title.as_deref(), Some("both"));
    assert!(both.has_totp);
    // Every other method is closed to it, whatever the grants say.
    assert!(matches!(
        f.service
            .read_secret_item(&Caller::BuiltinAgent, &grants, seeded.s3.clone())
            .await,
        Err(HaexError::PasswordsForbidden)
    ));
    assert!(matches!(
        f.service
            .create_item(&Caller::BuiltinAgent, &grants, entry("x", &["s3"]), None)
            .await,
        Err(HaexError::PasswordsForbidden)
    ));
    assert!(matches!(
        f.service.load_overview(&Caller::BuiltinAgent).await,
        Err(HaexError::PasswordsForbidden)
    ));
    assert!(matches!(
        f.service
            .reveal(
                &Caller::BuiltinAgent,
                seeded.s3.clone(),
                haex_lib::passwords::model::SecretField::Password
            )
            .await,
        Err(HaexError::PasswordsForbidden)
    ));
}

#[tokio::test]
async fn the_agent_search_filters_by_words_tag_and_limit_and_shows_no_username() {
    let f = fixture();
    seed(&f).await;
    let agent = Caller::BuiltinAgent;
    let all = f
        .service
        .agent_search(&agent, &[], None, None, None)
        .await
        .expect("all");
    assert_eq!(all.len(), 4);
    let by_word = f
        .service
        .agent_search(&agent, &[], Some("BANK".to_string()), None, None)
        .await
        .expect("by word");
    let mut titles: Vec<_> = by_word.iter().filter_map(|h| h.title.clone()).collect();
    titles.sort();
    assert_eq!(
        titles,
        ["bank", "both"],
        "the word is found in a title and in a tag name"
    );
    let by_tag = f
        .service
        .agent_search(&agent, &[], None, Some("S3".to_string()), None)
        .await
        .expect("by tag");
    assert_eq!(by_tag.len(), 2);
    let limited = f
        .service
        .agent_search(&agent, &[], None, None, Some(1))
        .await
        .expect("limited");
    assert_eq!(limited.len(), 1);
    let json = serde_json::to_string(&all).expect("json");
    for hidden in ["user-of-", "example.invalid", MARKER] {
        assert!(!json.contains(hidden), "{hidden} in {json}");
    }
    // Only the built-in agent searches this way.
    for caller in outside_callers() {
        let result = f.service.agent_search(&caller, &[], None, None, None).await;
        assert!(
            matches!(result, Err(HaexError::PasswordsForbidden)),
            "{caller:?}"
        );
    }
    let user = f
        .service
        .agent_search(&Caller::User, &[], None, None, None)
        .await;
    assert!(matches!(user, Err(HaexError::PasswordsForbidden)));
}

/// Spec 021 US5: an external agent searches only the entries its read grant covers, with the same
/// narrow headers; without a grant it gets nothing.
#[tokio::test]
async fn an_external_agent_searches_only_the_entries_of_its_grant() {
    let f = fixture();
    seed(&f).await;
    let agent = Caller::ExternalAgent {
        id: "claude".to_string(),
    };
    let grant = [Grant::new(GrantAction::Read, Scope::tags(["S3"]))];
    let found = f
        .service
        .agent_search(&agent, &grant, None, None, None)
        .await
        .expect("in scope");
    assert_eq!(found.len(), 2);
    assert!(found
        .iter()
        .all(|header| header.tags.iter().any(|tag| tag.eq_ignore_ascii_case("s3"))));
    let json = serde_json::to_string(&found).expect("json");
    for hidden in ["user-of-", "example.invalid", MARKER] {
        assert!(!json.contains(hidden), "{hidden} in {json}");
    }
    let refused = f.service.agent_search(&agent, &[], None, None, None).await;
    assert!(matches!(refused, Err(HaexError::PasswordsForbidden)));
}
