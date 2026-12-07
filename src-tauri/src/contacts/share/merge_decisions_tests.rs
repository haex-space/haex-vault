//! How the add, update and skip decisions of a share change the values of a contact and avoid duplicates.

use super::*;

#[tokio::test]
async fn a_mobile_number_stays_when_a_share_with_only_an_email_is_added() {
    let vault = test_vault();
    let id = anna(&vault).await;
    let share = text(&envelope(
        vec![value("email", "work", "anna@example.org")],
        None,
    ));
    let after = read_in(&vault, &share, &id, vec![]).await.expect("read in");
    let values = values_of(&after);
    assert!(values.contains(&("phone".to_owned(), "0170 1111".to_owned())));
    assert!(values.contains(&("email".to_owned(), "anna@example.org".to_owned())));
    assert_eq!(after.name, "Anna Beck", "a filled name stays");
}

#[tokio::test]
async fn add_is_the_default_update_replaces_only_that_value_and_skip_leaves_it() {
    let vault = test_vault();
    let id = vault
        .service
        .create(
            &Caller::User,
            &[],
            person(
                "Anna",
                "Beck",
                vec![
                    input("email", "work", "old@example.org"),
                    input("email", "home", "keep@example.org"),
                ],
            ),
        )
        .await
        .expect("create")
        .id;
    let before = contact(&vault, &id).await;
    let old = before
        .values
        .iter()
        .find(|v| v.value == "old@example.org")
        .expect("old")
        .id
        .clone();
    let share = text(&envelope(
        vec![value("email", "work", "new@example.org")],
        None,
    ));
    let preview = preview_into(&vault, &share, &id).await;
    let item = preview
        .items
        .iter()
        .find(|item| item.value == "new@example.org")
        .expect("item")
        .id;

    let updated = read_in(
        &vault,
        &share,
        &id,
        vec![decision(item, Choice::Update, Some(&old))],
    )
    .await
    .expect("update");
    let emails: Vec<_> = values_of(&updated).into_iter().map(|(_, v)| v).collect();
    assert!(emails.contains(&"new@example.org".to_owned()));
    assert!(
        !emails.contains(&"old@example.org".to_owned()),
        "that one was replaced"
    );
    assert!(
        emails.contains(&"keep@example.org".to_owned()),
        "the other stays"
    );

    let vault2 = test_vault();
    let id2 = anna(&vault2).await;
    let preview2 = preview_into(&vault2, &share, &id2).await;
    let item2 = preview2
        .items
        .iter()
        .find(|item| item.value == "new@example.org")
        .expect("item")
        .id;
    let skipped = read_in(
        &vault2,
        &share,
        &id2,
        vec![decision(item2, Choice::Skip, None)],
    )
    .await
    .expect("skip");
    assert!(!values_of(&skipped)
        .iter()
        .any(|(_, v)| v == "new@example.org"));
}

#[tokio::test]
async fn two_updates_cannot_replace_the_same_value() {
    let vault = test_vault();
    let id = vault
        .service
        .create(
            &Caller::User,
            &[],
            person(
                "Anna",
                "Beck",
                vec![input("email", "work", "old@example.org")],
            ),
        )
        .await
        .expect("create")
        .id;
    let before = contact(&vault, &id).await;
    let old = before
        .values
        .iter()
        .find(|value| value.value == "old@example.org")
        .expect("old")
        .id
        .clone();
    let share = text(&envelope(
        vec![
            value("email", "work", "first@example.org"),
            value("email", "home", "second@example.org"),
        ],
        None,
    ));
    let preview = preview_into(&vault, &share, &id).await;
    let items: Vec<_> = preview
        .items
        .iter()
        .filter(|item| item.value.ends_with("@example.org"))
        .collect();
    assert_eq!(items.len(), 2);
    let error = read_in(
        &vault,
        &share,
        &id,
        items
            .iter()
            .map(|item| decision(item.id, Choice::Update, Some(&old)))
            .collect(),
    )
    .await
    .expect_err("duplicate updates must be rejected");
    assert!(matches!(error, HaexError::ShareInvalid { .. }));
    let after = contact(&vault, &id).await;
    assert_eq!(
        values_of(&after),
        vec![("email".to_owned(), "old@example.org".to_owned())]
    );
}

#[tokio::test]
async fn an_identical_value_is_never_duplicated_and_two_shares_lose_nothing() {
    let vault = test_vault();
    let id = anna(&vault).await;
    let first = text(&envelope(
        vec![
            value("phone", "mobile", "0170 1111"),
            value("email", "work", "a@example.org"),
        ],
        None,
    ));
    let second = text(&envelope(
        vec![value("email", "home", "b@example.org")],
        None,
    ));
    read_in(&vault, &first, &id, vec![]).await.expect("first");
    let after = read_in(&vault, &second, &id, vec![]).await.expect("second");
    let values = values_of(&after);
    assert_eq!(
        values
            .iter()
            .filter(|(k, v)| k == "phone" && v == "0170 1111")
            .count(),
        1
    );
    assert!(values.contains(&("email".to_owned(), "a@example.org".to_owned())));
    assert!(values.contains(&("email".to_owned(), "b@example.org".to_owned())));
}
