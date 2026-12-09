//! How reference placeholders resolve for the user and for callers from outside.

use super::*;

#[tokio::test]
async fn a_text_copied_from_the_editor_or_a_history_state_resolves_its_placeholders() {
    let f = fixture();
    let source = f.create(source_input("src")).await;
    let password = f.token(&source, RefMarkKind::Password, None).await;
    let pin = f.token(&source, RefMarkKind::Extra, Some("PIN")).await;
    let resolve = |item_id: Option<String>, field: TextField, text: String| {
        f.service
            .resolve_text(&Caller::User, item_id, field, text.into())
    };
    // A new entry has no id yet; a placeholder to another entry still resolves.
    let copied = resolve(None, TextField::Password, format!("{password}-x"))
        .await
        .expect("resolve");
    assert_eq!(copied.as_str(), format!("{MARKER}-password-x"));
    let copied = resolve(
        Some(source.clone()),
        TextField::KeyValue {
            key: "Kopie".to_string(),
        },
        pin,
    )
    .await
    .expect("resolve");
    assert_eq!(copied.as_str(), format!("{MARKER}-pin"));
    // Text without a placeholder stays as it is.
    let copied = resolve(None, TextField::Note, "plain {$ text".to_string())
        .await
        .expect("plain");
    assert_eq!(copied.as_str(), "plain {$ text");
    // A placeholder that does not resolve is an error, never the text (FR-045).
    let missing = "00000000-0000-4000-8000-0000000000fe";
    assert!(resolve(
        None,
        TextField::Username,
        format!("{{${missing}:password}}")
    )
    .await
    .is_err());
    // Only the user copies.
    assert!(f
        .service
        .resolve_text(
            &Caller::Extension {
                id: "ext".to_string()
            },
            None,
            TextField::Note,
            "x".to_string().into(),
        )
        .await
        .is_err());
}

#[tokio::test]
async fn reveal_copy_and_the_single_entry_read_resolve_for_the_user() {
    let f = fixture();
    let (source, target) = f.pair().await;
    assert_eq!(
        f.reveal_password(&target).await.expect("reveal"),
        format!("x-{MARKER}-password")
    );
    let copied = f
        .service
        .copy_value(&Caller::User, target.clone(), CopyField::Username)
        .await
        .expect("copy");
    assert_eq!(copied.as_str(), "anna");

    // A change of the source shows in the target at once.
    f.update(
        &source,
        ItemPatch {
            password: Patch::Set("changed".to_string()),
            ..ItemPatch::default()
        },
    )
    .await
    .expect("update");
    assert_eq!(
        f.reveal_password(&target).await.expect("reveal"),
        "x-changed"
    );

    let (caller, grants) = outside(&["src", "dst"]);
    let item = f
        .service
        .read_secret_item(&caller, &grants, target.clone())
        .await
        .expect("read");
    assert_eq!(item.username.as_deref(), Some("anna"));
    assert_eq!(item.password.as_deref(), Some("x-changed"));
}

#[tokio::test]
async fn a_source_outside_the_scope_or_in_the_trash_is_absent_for_a_caller_from_outside() {
    let f = fixture();
    let (source, target) = f.pair().await;
    // The grant covers the target, not the source: the fields are absent, nothing hints why.
    let (caller, grants) = outside(&["dst"]);
    let item = f
        .service
        .read_secret_item(&caller, &grants, target.clone())
        .await
        .expect("read");
    assert_eq!(item.username, None);
    assert_eq!(item.password, None);
    assert!(!format!("{item:?}").contains(MARKER));

    // In the trash the source is still visible to the user, not to a caller from outside.
    f.service
        .trash_targets(
            &Caller::User,
            vec![Target {
                kind: TargetKind::Item,
                id: source.clone(),
            }],
        )
        .await
        .expect("trash");
    assert_eq!(
        f.reveal_password(&target).await.expect("reveal"),
        format!("x-{MARKER}-password")
    );
    let (caller, grants) = outside(&["src", "dst"]);
    let item = f
        .service
        .read_secret_item(&caller, &grants, target)
        .await
        .expect("read");
    assert_eq!(item.password, None);
}

#[tokio::test]
async fn lists_for_callers_from_outside_never_show_a_placeholder() {
    let f = fixture();
    let (_, target) = f.pair().await;
    let plain = f
        .create(ItemInput {
            title: Some("Plain".to_string()),
            username: Some("price {$ 5".to_string()),
            tags: vec!["dst".to_string()],
            ..ItemInput::default()
        })
        .await;
    let (caller, grants) = outside(&["dst"]);
    let Headers::Items(headers) = f
        .service
        .list_headers(&caller, &grants)
        .await
        .expect("list")
    else {
        panic!("items expected");
    };
    let header = headers.iter().find(|h| h.id == target).expect("target");
    assert_eq!(header.username, None, "the placeholder is blanked");
    assert!(header.has_password, "a placeholder counts as a password");
    let plain = headers.iter().find(|h| h.id == plain).expect("plain");
    assert_eq!(plain.username.as_deref(), Some("price {$ 5"));

    // The user's overview stays raw; the window shows marks.
    let overview = f
        .service
        .load_overview(&Caller::User)
        .await
        .expect("overview");
    let raw = overview
        .headers
        .iter()
        .find(|h| h.id == target)
        .expect("target");
    assert!(raw.username.as_deref().is_some_and(|u| u.starts_with("{$")));
}
