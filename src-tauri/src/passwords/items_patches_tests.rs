//! Patching passwords, custom fields and timestamps, and stale tokens.

use super::*;

#[test]
fn a_patch_without_the_password_leaves_it_unchanged() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &full_input());
    let before = detail(&db, &id).header.updated_at.expect("stamp");
    let patch = ItemPatch {
        title: Patch::Set("Renamed".to_string()),
        ..ItemPatch::default()
    };
    write(&db, |tx| items::update_item(tx, &id, &before, &patch)).expect("update");
    assert_eq!(
        raw(
            &db,
            "SELECT password FROM haex_passwords_item_details WHERE id = ?1",
            &id
        )
        .as_deref(),
        Some(&*format!("{MARKER}-password"))
    );
    assert_eq!(detail(&db, &id).header.title.as_deref(), Some("Renamed"));
}

#[test]
fn a_patch_replaces_or_clears_the_password() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &full_input());
    let mut stamp = detail(&db, &id).header.updated_at.expect("stamp");
    let set = ItemPatch {
        password: Patch::Set("new-password".to_string()),
        ..ItemPatch::default()
    };
    stamp = write(&db, |tx| items::update_item(tx, &id, &stamp, &set)).expect("set");
    assert_eq!(
        raw(
            &db,
            "SELECT password FROM haex_passwords_item_details WHERE id = ?1",
            &id
        )
        .as_deref(),
        Some("new-password")
    );
    let clear = ItemPatch {
        password: Patch::Clear,
        ..ItemPatch::default()
    };
    write(&db, |tx| items::update_item(tx, &id, &stamp, &clear)).expect("clear");
    assert_eq!(
        raw(
            &db,
            "SELECT password FROM haex_passwords_item_details WHERE id = ?1",
            &id
        ),
        None
    );
    assert!(!detail(&db, &id).header.has_password);
}

#[test]
fn custom_fields_without_a_value_keep_it_and_empty_keys_are_dropped() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &full_input());
    let d = detail(&db, &id);
    let field_id = d.key_values[0].id.clone();
    let stamp = d.header.updated_at.expect("stamp");
    let patch = ItemPatch {
        key_values: Some(vec![
            KeyValuePatch {
                id: Some(field_id.clone()),
                key: "PIN code".to_string(),
                value: None,
            },
            KeyValuePatch {
                id: None,
                key: String::new(),
                value: Some("dropped".to_string()),
            },
            KeyValuePatch {
                id: None,
                key: "Recovery".to_string(),
                value: Some("r-1".to_string()),
            },
        ]),
        ..ItemPatch::default()
    };
    write(&db, |tx| items::update_item(tx, &id, &stamp, &patch)).expect("update");
    let after = detail(&db, &id);
    assert_eq!(after.key_values.len(), 2);
    let kept = after
        .key_values
        .iter()
        .find(|f| f.id == field_id)
        .expect("kept");
    assert_eq!(kept.key.as_deref(), Some("PIN code"));
    assert_eq!(
        raw(
            &db,
            "SELECT value FROM haex_passwords_item_key_values WHERE id = ?1",
            &field_id
        )
        .as_deref(),
        Some(&*format!("{MARKER}-pin")),
        "a missing value keeps the stored one"
    );
    // A list without a stored field removes it.
    let stamp = after.header.updated_at.expect("stamp");
    let only_new = ItemPatch {
        key_values: Some(vec![]),
        ..ItemPatch::default()
    };
    write(&db, |tx| items::update_item(tx, &id, &stamp, &only_new)).expect("replace");
    assert!(detail(&db, &id).key_values.is_empty());
}

#[test]
fn updated_at_changes_on_every_update() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &full_input());
    let first = detail(&db, &id).header.updated_at.expect("stamp");
    let patch = ItemPatch::default();
    let second = write(&db, |tx| items::update_item(tx, &id, &first, &patch)).expect("update");
    assert_ne!(first, second);
    assert!(second > first, "{first} < {second}");
    assert_eq!(second.len(), 24);
    assert_eq!(
        detail(&db, &id).header.updated_at.as_deref(),
        Some(&*second)
    );
}

#[test]
fn a_stale_token_or_a_missing_entry_is_a_conflict() {
    let (_dir, db) = open_test_vault();
    let id = create(&db, &full_input());
    let first = detail(&db, &id).header.updated_at.expect("stamp");
    let patch = ItemPatch {
        title: Patch::Set("A".to_string()),
        ..ItemPatch::default()
    };
    write(&db, |tx| items::update_item(tx, &id, &first, &patch)).expect("first update");
    // The token is now stale.
    let stale = write(&db, |tx| items::update_item(tx, &id, &first, &patch));
    assert!(matches!(
        stale,
        Err(HaexError::PasswordsConflict { reason }) if reason == "changed"
    ));
    let missing = write(&db, |tx| items::update_item(tx, "nope", &first, &patch));
    assert!(matches!(
        missing,
        Err(HaexError::PasswordsConflict { reason }) if reason == "deleted"
    ));
    assert_eq!(detail(&db, &id).header.title.as_deref(), Some("A"));
}
