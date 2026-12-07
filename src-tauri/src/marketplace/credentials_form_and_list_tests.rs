//! The login form, the list of entries to choose from and the sources built from them.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_form_leaves_no_entry_behind() {
    let (_dir, db) = vault();
    let pw = passwords(&db);

    let mut http = input("Plain", MarketplaceAuthType::Bearer);
    http.base_url = "http://market.example".to_owned();
    http.new_credentials = Some(typed(None, TOKEN));
    assert_eq!(
        reason(save(&db, &pw, http, 1).await.unwrap_err()),
        kinds::INSECURE_CREDENTIALS
    );

    let mut nameless = input("Basic", MarketplaceAuthType::Basic);
    nameless.new_credentials = Some(typed(None, "pass"));
    assert!(matches!(
        save(&db, &pw, nameless, 2).await.unwrap_err(),
        HaexError::InvalidInput { .. }
    ));

    let mut missing = input("Nothing", MarketplaceAuthType::Bearer);
    missing.new_credentials = None;
    assert_eq!(
        reason(save(&db, &pw, missing, 3).await.unwrap_err()),
        kinds::CREDENTIALS_REQUIRED
    );

    let listed = credentials::candidates(&db, MarketplaceAuthType::Bearer)
        .await
        .unwrap();
    assert!(listed.is_empty(), "nothing was created: {listed:?}");
    assert!(list_views(&db)
        .await
        .unwrap()
        .iter()
        .all(|v| v.name != "Plain"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_to_choose_from_fits_the_auth_type_and_shows_no_secret() {
    let (_dir, db) = vault();
    let pw = passwords(&db);
    let beta = user_entry(&pw, "beta", None, Some(TOKEN), &[]).await;
    let alpha = user_entry(&pw, "Alpha", Some("ada"), Some("pass"), &[]).await;
    let tagged = user_entry(&pw, "Zulu", Some("zed"), Some("pass"), &[TAG]).await;
    user_entry(&pw, "No password", Some("ada"), None, &[]).await;
    pw.create_owned_item(
        &Caller::Internal { feature: "storage" },
        ItemInput {
            title: Some("S3: other".to_owned()),
            username: Some("AKID".to_owned()),
            password: Some("secret".to_owned()),
            ..ItemInput::default()
        },
    )
    .await
    .unwrap();

    let ids = |list: Vec<_>| -> Vec<String> {
        list.into_iter()
            .map(|c: crate::remote_storage::model::CredentialsCandidate| c.id)
            .collect()
    };
    let basic = credentials::candidates(&db, MarketplaceAuthType::Basic)
        .await
        .unwrap();
    assert!(!format!("{basic:?}").contains(TOKEN));
    assert_eq!(
        ids(basic),
        [tagged.clone(), alpha.clone()],
        "tagged first, no token-only entry"
    );
    let bearer = credentials::candidates(&db, MarketplaceAuthType::Bearer)
        .await
        .unwrap();
    assert_eq!(
        ids(bearer),
        [tagged, alpha, beta],
        "a token needs no user name; another function's entry is no choice"
    );
    assert!(credentials::candidates(&db, MarketplaceAuthType::None)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_is_a_source_with_its_login_or_without_a_request() {
    let (_dir, db) = vault();
    let pw = passwords(&db);
    let item = user_entry(&pw, "Token", None, Some(TOKEN), &[]).await;
    let ask = |row: MarketplaceRow| {
        let (pw, db) = (passwords(&db), db.clone());
        async move { source_of(&pw, &db, &row).await.unwrap() }
    };

    let open = ask(row(
        "a",
        MarketplaceAuthType::None,
        None,
        "https://a.example",
    ))
    .await;
    assert!(open.auth.is_none() && open.unavailable.is_none());

    let login = ask(row(
        "b",
        MarketplaceAuthType::Bearer,
        Some(&item),
        "https://b.example",
    ))
    .await;
    assert!(login.auth.is_some() && login.unavailable.is_none());

    let later = ask(row(
        "c",
        MarketplaceAuthType::Bearer,
        Some("later"),
        "https://c.example",
    ))
    .await;
    assert_eq!(later.unavailable, Some(SourceErrorKind::CredentialsSyncing));
    assert!(later.auth.is_none());

    let none = ask(row(
        "d",
        MarketplaceAuthType::Basic,
        None,
        "https://d.example",
    ))
    .await;
    assert_eq!(none.unavailable, Some(SourceErrorKind::CredentialsMissing));

    let wrong_kind = ask(row(
        "e",
        MarketplaceAuthType::Basic,
        Some(&item),
        "https://e.example",
    ))
    .await;
    assert_eq!(
        wrong_kind.unavailable,
        Some(SourceErrorKind::CredentialsMissing)
    );

    let plain = ask(row(
        "f",
        MarketplaceAuthType::Bearer,
        Some(&item),
        "http://f.example",
    ))
    .await;
    assert_eq!(
        plain.unavailable,
        Some(SourceErrorKind::InsecureCredentials)
    );
    assert!(plain.auth.is_none(), "the login is not even read for http");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disabled_marketplace_is_not_a_source() {
    let (_dir, db) = vault();
    let mut off = row("b", MarketplaceAuthType::None, None, "https://b.example");
    off.enabled = false;
    let rows = [
        row("a", MarketplaceAuthType::None, None, "https://a.example"),
        off,
        row("c", MarketplaceAuthType::Basic, None, "https://c.example"),
    ];

    let sources: Vec<Source> = sources_of(&passwords(&db), &db, &rows, None).await.unwrap();

    let ids: Vec<&str> = sources.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["a", "c"]);
    assert_eq!(
        sources[1].unavailable,
        Some(SourceErrorKind::CredentialsMissing)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_shows_the_state_of_each_login() {
    let (_dir, db) = vault();
    let pw = passwords(&db);
    let item = user_entry(&pw, "Token", None, Some(TOKEN), &[]).await;
    let mut form = input("Private", MarketplaceAuthType::Bearer);
    form.credentials_item_id = Some(item.clone());
    save(&db, &pw, form, 1).await.unwrap();
    let mut form = input("Open", MarketplaceAuthType::None);
    form.base_url = "https://open.example".to_owned();
    save(&db, &pw, form, 2).await.unwrap();

    let states = |views: Vec<crate::marketplace::model::MarketplaceView>| {
        views.into_iter().map(|v| v.credentials).collect::<Vec<_>>()
    };
    let before = states(list_views(&db).await.unwrap());
    assert!(before.contains(&MarketplaceCredentialsState::Present));
    assert!(before.contains(&MarketplaceCredentialsState::None));

    pw.trash_targets(
        &Caller::User,
        vec![Target {
            kind: TargetKind::Item,
            id: item,
        }],
    )
    .await
    .unwrap();
    let after = states(list_views(&db).await.unwrap());
    assert!(after.contains(&MarketplaceCredentialsState::Missing));
    assert!(!after.contains(&MarketplaceCredentialsState::Present));
}
