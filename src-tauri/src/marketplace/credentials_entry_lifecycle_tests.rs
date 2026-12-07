//! The login entry of a marketplace: its state, headers, creation, ownership and removal.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn an_entry_is_present_missing_or_not_yet_arrived() {
    let (_dir, db) = vault();
    let pw = passwords(&db);
    let bearer = MarketplaceAuthType::Bearer;

    let good = user_entry(&pw, "Token", None, Some(TOKEN), &[]).await;
    assert_eq!(
        credentials::state(&db, bearer, &good).await.unwrap(),
        MarketplaceCredentialsState::Present
    );
    assert_eq!(
        credentials::state(&db, bearer, "not-arrived")
            .await
            .unwrap(),
        MarketplaceCredentialsState::Syncing
    );

    let empty = user_entry(&pw, "No token", Some("someone"), None, &[]).await;
    assert_eq!(
        credentials::state(&db, bearer, &empty).await.unwrap(),
        MarketplaceCredentialsState::Missing,
        "an entry without a password cannot log in"
    );

    pw.trash_targets(
        &Caller::User,
        vec![Target {
            kind: TargetKind::Item,
            id: good.clone(),
        }],
    )
    .await
    .expect("the user moves it to the trash");
    assert_eq!(
        credentials::state(&db, bearer, &good).await.unwrap(),
        MarketplaceCredentialsState::Missing
    );

    let created = credentials::create(
        &pw,
        "Team",
        "https://market.example",
        bearer,
        &typed(None, TOKEN),
    )
    .await
    .unwrap();
    credentials::delete(&pw, &created).await.unwrap();
    assert_eq!(
        credentials::state(&db, bearer, &created).await.unwrap(),
        MarketplaceCredentialsState::Missing,
        "the delete marker says it was deleted, not that it is on its way"
    );
    credentials::delete(&pw, &created)
        .await
        .expect("deleting it again is fine");
}

#[tokio::test(flavor = "multi_thread")]
async fn bearer_and_basic_headers_are_built_from_entries() {
    let (_dir, db) = vault();
    let pw = passwords(&db);
    let ready = |login: Login| match login {
        Login::Ready(header) => header.expose().to_owned(),
        other => panic!("not ready: {other:?}"),
    };

    let token = user_entry(&pw, "Token", None, Some(TOKEN), &[]).await;
    let login = credentials::read(&pw, &db, MarketplaceAuthType::Bearer, &token)
        .await
        .unwrap();
    assert_eq!(ready(login), format!("Bearer {TOKEN}"));

    let account = user_entry(&pw, "Account", Some("ada"), Some("pass"), &[]).await;
    let login = credentials::read(&pw, &db, MarketplaceAuthType::Basic, &account)
        .await
        .unwrap();
    assert_eq!(ready(login), "Basic YWRhOnBhc3M=");

    let nameless = credentials::read(&pw, &db, MarketplaceAuthType::Basic, &token)
        .await
        .unwrap();
    assert!(
        matches!(nameless, Login::Missing),
        "basic needs a user name"
    );

    let unknown = credentials::read(&pw, &db, MarketplaceAuthType::Bearer, "later")
        .await
        .unwrap();
    assert!(matches!(unknown, Login::Syncing));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_form_creates_a_tagged_entry_only_the_user_and_this_module_see() {
    let (_dir, db) = vault();
    let pw = passwords(&db);
    let mut form = input("Private", MarketplaceAuthType::Bearer);
    form.new_credentials = Some(typed(None, TOKEN));

    let saved = save(&db, &pw, form, 1).await.unwrap();
    let item = saved
        .credentials_item_id
        .clone()
        .expect("the row points at an entry");
    assert_eq!(saved.credentials, MarketplaceCredentialsState::Present);
    let entry = saved.credentials_entry.expect("its title shows");
    assert_eq!(entry.title.as_deref(), Some("Marketplace: Private"));
    assert!(entry.owned);

    let header = header(&db, &item).await.expect("the user sees it");
    assert_eq!(header.owner.as_deref(), Some(FEATURE));
    assert!(header.tags.iter().any(|tag| tag.name == TAG));

    let other = Caller::Internal { feature: "storage" };
    let hidden = pw
        .read_secret_item(&other, &grants(), item.clone())
        .await
        .unwrap_err();
    assert!(
        matches!(hidden, HaexError::PasswordsNotFound),
        "rule Z14: another HaexVault function does not see it"
    );
    assert!(matches!(
        credentials::read(&pw, &db, MarketplaceAuthType::Bearer, &item)
            .await
            .unwrap(),
        Login::Ready(_)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_the_entry_in_the_password_manager_warns_and_names_the_marketplace() {
    let (_dir, db) = vault();
    let usage = Arc::new(UsageRegistry::new());
    let handle = db.clone();
    usage.register(Arc::new(MarketplaceUsage::new(move || {
        Some(handle.clone())
    })));
    let pw = PasswordsService::with_usage(db.clone(), usage);

    let mut form = input("Private", MarketplaceAuthType::Bearer);
    form.new_credentials = Some(typed(None, TOKEN));
    let created = save(&db, &pw, form, 1)
        .await
        .unwrap()
        .credentials_item_id
        .unwrap();
    let chosen = user_entry(&pw, "Mine", None, Some(TOKEN), &[]).await;
    let unused = user_entry(&pw, "Unused", None, Some(TOKEN), &[]).await;
    let mut form = input("Other", MarketplaceAuthType::Bearer);
    form.credentials_item_id = Some(chosen.clone());
    save(&db, &pw, form, 2).await.unwrap();

    let features = tokio::task::spawn_blocking(move || {
        [created, chosen, unused].map(|id| pw.item_usage(&Caller::User, &id).expect("usage"))
    })
    .await
    .expect("join");
    let named = vec![FEATURE.to_owned()];
    assert_eq!(features, [named.clone(), named, Vec::<String>::new()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_entry_the_user_chose_keeps_its_owner_and_tags_and_outlives_the_marketplace() {
    let (_dir, db) = vault();
    let pw = passwords(&db);
    let mine = user_entry(&pw, "Mine", None, Some(TOKEN), &["work"]).await;
    let mut form = input("Private", MarketplaceAuthType::Bearer);
    form.credentials_item_id = Some(mine.clone());

    let saved = save(&db, &pw, form, 1).await.unwrap();

    let header_after = header(&db, &mine).await.expect("still there");
    assert_eq!(header_after.owner, None, "it stays the user's own entry");
    let tags: Vec<&str> = header_after.tags.iter().map(|t| t.name.as_str()).collect();
    assert!(tags.contains(&"work") && tags.contains(&TAG), "{tags:?}");
    assert!(!saved.credentials_entry.expect("title").owned);

    delete(&db, &pw, saved.id).await.unwrap();
    assert!(
        header(&db, &mine).await.is_some(),
        "an entry of the user is never deleted with a marketplace"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_entry_the_form_created_goes_when_the_marketplace_goes_or_stops_needing_it() {
    let (_dir, db) = vault();
    let pw = passwords(&db);
    let mut form = input("Private", MarketplaceAuthType::Basic);
    form.new_credentials = Some(typed(Some("ada"), "pass"));
    let first = save(&db, &pw, form.clone(), 1).await.unwrap();
    let first_item = first.credentials_item_id.clone().unwrap();

    // Typing a new login replaces the entry.
    let mut change = form.clone();
    change.id = Some(first.id.clone());
    change.new_credentials = Some(typed(Some("ada"), "other"));
    let changed = save(&db, &pw, change, 2).await.unwrap();
    let second_item = changed.credentials_item_id.clone().unwrap();
    assert_ne!(first_item, second_item);
    assert!(
        header(&db, &first_item).await.is_none(),
        "the old entry went"
    );

    // Switching the login off removes the entry too.
    let mut off = input("Private", MarketplaceAuthType::None);
    off.id = Some(first.id.clone());
    let off = save(&db, &pw, off, 3).await.unwrap();
    assert_eq!(off.credentials_item_id, None);
    assert!(header(&db, &second_item).await.is_none());

    // And deleting the marketplace.
    let third = save(&db, &pw, form, 4).await.unwrap();
    let third_item = third.credentials_item_id.clone().unwrap();
    delete(&db, &pw, third.id).await.unwrap();
    assert!(header(&db, &third_item).await.is_none());
}
