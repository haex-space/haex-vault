//! Entries, edits, tags and renames made on two devices converging after sync.

use super::*;

#[tokio::test]
async fn an_entry_created_on_one_device_appears_on_the_other_with_everything() {
    let (a, b) = (Dev::new(), Dev::new());
    let id = create(&a, full_item("Mail", &["work"])).await;
    settle(&a, &b);
    let detail = b
        .service
        .get_item(&Caller::User, id.clone())
        .await
        .expect("on B");
    assert_eq!(detail.header.title.as_deref(), Some("Mail"));
    assert_eq!(detail.header.tags.len(), 1);
    assert_eq!(detail.key_values.len(), 1);
    assert_eq!(password_of(&b, &id).await, format!("{MARKER}-pw"));
}

#[tokio::test]
async fn concurrent_edits_of_title_and_password_both_survive() {
    let (a, b) = (Dev::new(), Dev::new());
    let id = create(&a, full_item("Before", &[])).await;
    settle(&a, &b);
    let token_a = a
        .service
        .get_item(&Caller::User, id.clone())
        .await
        .unwrap()
        .header
        .updated_at
        .unwrap();
    let token_b = b
        .service
        .get_item(&Caller::User, id.clone())
        .await
        .unwrap()
        .header
        .updated_at
        .unwrap();
    a.service
        .update_item(
            &Caller::User,
            &[],
            id.clone(),
            token_a,
            ItemPatch {
                title: Patch::Set("Title from A".to_string()),
                ..ItemPatch::default()
            },
        )
        .await
        .expect("A edits the title");
    b.service
        .update_item(
            &Caller::User,
            &[],
            id.clone(),
            token_b,
            ItemPatch {
                password: Patch::Set(format!("{MARKER}-from-B")),
                ..ItemPatch::default()
            },
        )
        .await
        .expect("B edits the password");
    settle(&a, &b);
    for dev in [&a, &b] {
        let detail = dev
            .service
            .get_item(&Caller::User, id.clone())
            .await
            .expect("get");
        assert_eq!(detail.header.title.as_deref(), Some("Title from A"));
        assert_eq!(password_of(dev, &id).await, format!("{MARKER}-from-B"));
    }
}

#[tokio::test]
async fn a_tag_two_devices_make_independently_is_one_tag_and_every_entry_keeps_it() {
    let (a, b) = (Dev::new(), Dev::new());
    let first = create(&a, full_item("On A", &["Shared"])).await;
    let second = create(&b, full_item("On B", &["shared"])).await;
    settle(&a, &b);
    for dev in [&a, &b] {
        assert_eq!(
            dev.count("SELECT COUNT(*) FROM haex_passwords_tags"),
            1,
            "one tag row"
        );
        for id in [&first, &second] {
            let detail = dev
                .service
                .get_item(&Caller::User, id.clone())
                .await
                .expect("get");
            assert_eq!(detail.header.tags.len(), 1, "{id} keeps its tag");
        }
    }
}

#[tokio::test]
async fn a_rename_race_with_equal_names_does_not_stall_the_pull_and_reconciles() {
    let (a, b) = (Dev::new(), Dev::new());
    // A makes "Alpha" and renames it to "Beta"; B makes "Beta" by name: two ids, one name.
    let on_a = create(&a, full_item("On A", &["Alpha"])).await;
    let tag_id = a
        .service
        .get_item(&Caller::User, on_a.clone())
        .await
        .unwrap()
        .header
        .tags[0]
        .id
        .clone();
    a.service
        .rename_tag(&Caller::User, vec![tag_id], "Beta".to_string())
        .await
        .expect("rename");
    let on_b = create(&b, full_item("On B", &["Beta"])).await;
    settle(&a, &b);
    for dev in [&a, &b] {
        assert_eq!(
            dev.count("SELECT COUNT(*) FROM haex_passwords_tags"),
            2,
            "no UNIQUE, so no halt"
        );
        assert_eq!(
            dev.count("SELECT COUNT(*) FROM haex_passwords_item_details"),
            2
        );
    }
    // The cleanup at the next open merges them; the merge syncs like any other change.
    let merged = a.service_db_reconcile();
    assert_eq!(merged, 1);
    settle(&a, &b);
    for dev in [&a, &b] {
        assert_eq!(dev.count("SELECT COUNT(*) FROM haex_passwords_tags"), 1);
        for id in [&on_a, &on_b] {
            let detail = dev
                .service
                .get_item(&Caller::User, id.clone())
                .await
                .expect("get");
            assert_eq!(detail.header.tags.len(), 1, "{id} keeps its tag");
            assert_eq!(detail.header.tags[0].name.to_lowercase(), "beta");
        }
    }
}
