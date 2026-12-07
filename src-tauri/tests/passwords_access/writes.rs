//! Creating and updating entries under a write grant and its tag scope.

use super::*;

#[tokio::test]
async fn a_write_grant_creates_only_entries_with_tags_of_its_scope() {
    let f = fixture();
    seed(&f).await;
    for caller in outside_callers() {
        let grants = write_grant("s3");
        let before = f
            .service
            .load_overview(&Caller::User)
            .await
            .expect("overview")
            .headers
            .len();
        let id = f
            .service
            .create_item(&caller, &grants, entry("fresh", &["s3"]), None)
            .await
            .expect("in scope");
        for bad in [&["s3", "other"][..], &["other"][..], &[][..]] {
            let result = f
                .service
                .create_item(&caller, &grants, entry("bad", bad), None)
                .await;
            assert!(
                matches!(result, Err(HaexError::PasswordsForbidden)),
                "{bad:?}: {result:?}"
            );
        }
        let after = f
            .service
            .load_overview(&Caller::User)
            .await
            .expect("overview")
            .headers
            .len();
        assert_eq!(after, before + 1, "only the in-scope create wrote");
        // The user sees the entry and can edit it (US6 scenario 8).
        let detail = f
            .service
            .get_item(&Caller::User, id.clone())
            .await
            .expect("user sees it");
        let token = detail.header.updated_at.expect("token");
        f.service
            .update_item(
                &Caller::User,
                &[],
                id,
                token,
                ItemPatch {
                    title: Patch::Set("edited by the user".to_string()),
                    ..ItemPatch::default()
                },
            )
            .await
            .expect("user edits");
    }
}

#[tokio::test]
async fn an_update_keeps_the_tags_outside_the_scope_and_cannot_leave_or_lift_the_entry() {
    let f = fixture();
    let seeded = seed(&f).await;
    let caller = Caller::Extension {
        id: "ext".to_string(),
    };
    let grants = write_grant("s3");
    let token = || async {
        f.service
            .get_item(&Caller::User, seeded.both.clone())
            .await
            .expect("detail")
            .header
            .updated_at
            .expect("token")
    };
    let tag_names = || async {
        let mut names: Vec<_> = f
            .service
            .get_item(&Caller::User, seeded.both.clone())
            .await
            .expect("detail")
            .header
            .tags
            .into_iter()
            .map(|t| t.name)
            .collect();
        names.sort();
        names
    };
    // The caller sees both tags.
    let listed = items_of(
        f.service
            .list_headers(&caller, &grants)
            .await
            .expect("list"),
    );
    let both = listed.iter().find(|h| h.id == seeded.both).expect("listed");
    assert_eq!(both.tags.len(), 2);

    // Sending only the in-scope tag keeps `bank`.
    f.service
        .update_item(
            &caller,
            &grants,
            seeded.both.clone(),
            token().await,
            ItemPatch {
                tags: Some(tags(&["s3"])),
                title: Patch::Set("renamed".to_string()),
                ..ItemPatch::default()
            },
        )
        .await
        .expect("update");
    assert_eq!(tag_names().await, ["bank", "s3"]);

    // Adding a tag outside the scope is refused and changes nothing.
    let lift = f
        .service
        .update_item(
            &caller,
            &grants,
            seeded.both.clone(),
            token().await,
            ItemPatch {
                tags: Some(tags(&["s3", "other"])),
                title: Patch::Set("must not be written".to_string()),
                ..ItemPatch::default()
            },
        )
        .await;
    assert!(matches!(lift, Err(HaexError::PasswordsForbidden)));

    // Removing the last in-scope tag is refused and leaves the entry unchanged.
    let leave = f
        .service
        .update_item(
            &caller,
            &grants,
            seeded.both.clone(),
            token().await,
            ItemPatch {
                tags: Some(tags(&["bank"])),
                title: Patch::Set("must not be written".to_string()),
                ..ItemPatch::default()
            },
        )
        .await;
    assert!(matches!(leave, Err(HaexError::PasswordsForbidden)));
    assert_eq!(tag_names().await, ["bank", "s3"]);
    let detail = f
        .service
        .get_item(&Caller::User, seeded.both.clone())
        .await
        .expect("detail");
    assert_eq!(detail.header.title.as_deref(), Some("renamed"));

    // An entry outside the scope is not there.
    let outside = f
        .service
        .update_item(
            &caller,
            &grants,
            seeded.bank.clone(),
            "x".to_string(),
            ItemPatch::default(),
        )
        .await;
    assert!(matches!(outside, Err(HaexError::PasswordsNotFound)));
}
