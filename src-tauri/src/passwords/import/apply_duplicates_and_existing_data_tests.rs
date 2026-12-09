//! Duplicates, passkeys, untouched vault data and the import preview.

use super::*;

#[tokio::test]
async fn duplicates_are_skipped_or_created_as_asked() {
    let (_dir, db, vault_db) = vault();
    let model = || model_of(vec![item("Same"), item("New")]);
    let skipped = import(
        &vault_db,
        model(),
        &existing_with("Same"),
        OnDuplicate::Skip,
        None,
        None,
    )
    .await
    .result
    .expect("skip");
    assert_eq!((skipped.imported, skipped.skipped_duplicates), (1, 1));
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        1
    );
    let created = import(
        &vault_db,
        model(),
        &existing_with("Same"),
        OnDuplicate::Create,
        None,
        None,
    )
    .await
    .result
    .expect("create");
    assert_eq!((created.imported, created.skipped_duplicates), (2, 0));
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        3
    );
}

#[tokio::test]
async fn a_passkey_with_a_known_credential_id_is_not_created_twice_and_is_listed() {
    let (_dir, db, vault_db) = vault();
    let mut a = item("A");
    a.passkeys = vec![passkey("cred-1")];
    let mut b = item("B");
    b.passkeys = vec![passkey("cred-1")];
    let report = import(
        &vault_db,
        model_of(vec![a, b]),
        &ExistingKeys::new(),
        OnDuplicate::Create,
        None,
        None,
    )
    .await
    .result
    .expect("import");
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_passkeys"),
        1
    );
    let rows: Vec<_> = report
        .needs_attention
        .iter()
        .filter(|r| r.kind == AttentionKind::PasskeyDuplicate)
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "B");
}

#[tokio::test]
async fn the_import_does_not_touch_what_the_vault_already_holds() {
    let (_dir, db, vault_db) = vault();
    let existing = vault_db
        .write(|tx| {
            crate::passwords::items::create_item(
                tx,
                &ItemInput {
                    title: Some("Mine".into()),
                    tags: vec!["mine".into()],
                    ..ItemInput::default()
                },
                None,
            )
            .map_err(Into::into)
        })
        .await
        .expect("existing");
    let before = counts(&db);
    let inject = failing_at(Step::Item(1));
    let _ = import(
        &vault_db,
        model_of(vec![item("A"), item("B")]),
        &ExistingKeys::new(),
        OnDuplicate::Create,
        None,
        Some(&inject),
    )
    .await;
    assert_eq!(counts(&db), before);
    assert_eq!(
        count(
            &db,
            &format!("SELECT COUNT(*) FROM haex_passwords_item_details WHERE id = '{existing}'")
        ),
        1
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_tags WHERE name = 'mine'"
        ),
        1
    );
}

#[test]
fn the_preview_counts_what_the_file_holds_and_names_the_problems() {
    let model = bitwarden();
    let mut existing = ExistingKeys::new();
    existing.insert(duplicate_key(
        Some("Mail"),
        Some("alice@example.invalid"),
        Some("https://mail.example.invalid"),
    ));
    let preview = preview(&model, &existing);
    assert_eq!(preview.entries, 9);
    assert_eq!(preview.groups, 2);
    assert_eq!(preview.trashed_entries, 1);
    assert_eq!(preview.history_states, 2);
    assert_eq!(preview.duplicates, 1);
    assert!(preview.warnings.contains(&"totp_invalid".to_string()));
}
