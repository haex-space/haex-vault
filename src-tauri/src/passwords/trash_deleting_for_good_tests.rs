//! Deleting from the trash for good, emptying it and the markers left.

use super::*;

#[test]
fn deleting_in_the_trash_removes_the_entry_and_everything_that_hangs_on_it() {
    let (_dir, db) = open_test_vault();
    let id = full_entry(&db);
    write(&db, |tx| trash::trash(tx, &[item_target(&id)])).expect("trash");
    let affected =
        write(&db, |tx| trash::delete_permanently(tx, &[item_target(&id)])).expect("delete");
    assert_eq!(affected, 1);
    for table in [
        "haex_passwords_item_details",
        "haex_passwords_item_key_values",
        "haex_passwords_item_tags",
        "haex_passwords_item_binaries",
        "haex_passwords_item_snapshots",
        "haex_passwords_snapshot_binaries",
        "haex_passwords_group_items",
        "haex_passwords_passkeys",
    ] {
        assert_eq!(
            count(&db, &format!("SELECT COUNT(*) FROM {table}")),
            0,
            "{table}"
        );
        assert!(
            markers(&db, table) >= 1,
            "{table}: every removed row leaves its own marker"
        );
    }
    // The tag itself and the binaries stay: the tag may be used elsewhere, the binaries are pruned
    // later, after the grace period.
    assert_eq!(count(&db, "SELECT COUNT(*) FROM haex_passwords_tags"), 1);
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_binaries"),
        2
    );
    // The last link is gone, so the binaries start their grace period.
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_binaries WHERE orphaned_at IS NOT NULL"
        ),
        2
    );
}

#[test]
fn a_binary_that_another_entry_still_links_is_not_marked() {
    let (_dir, db) = open_test_vault();
    let first = full_entry(&db);
    let second = item_in(&db, None);
    db.write(|tx| {
        tx.execute(
            "INSERT INTO haex_passwords_item_binaries (id, item_id, binary_hash, file_name) \
             VALUES ('ib2', ?1, 'h-attach', 'same.txt')",
            params![second],
        )?;
        Ok(())
    })
    .expect("shared link");
    write(&db, |tx| trash::trash(tx, &[item_target(&first)])).expect("trash");
    write(&db, |tx| {
        trash::delete_permanently(tx, &[item_target(&first)])
    })
    .expect("delete");
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_binaries WHERE hash = 'h-attach' AND orphaned_at IS NULL"),
        1
    );
}

#[test]
fn a_folder_is_deleted_bottom_up_with_its_entries() {
    let (_dir, db) = open_test_vault();
    let top = group(&db, "Top", None);
    let child = group(&db, "Child", Some(&top));
    item_in(&db, Some(&top));
    item_in(&db, Some(&child));
    write(&db, |tx| trash::trash(tx, &[group_target(&top)])).expect("trash");
    let affected = write(&db, |tx| {
        trash::delete_permanently(tx, &[group_target(&top)])
    })
    .expect("delete");
    assert_eq!(
        affected, 4,
        "two folders and two entries are counted one by one"
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        0
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE id <> 'trash'"
        ),
        0
    );
    assert!(markers(&db, "haex_passwords_groups") >= 2);
}

#[test]
fn only_what_is_in_the_trash_can_be_deleted_for_good_by_the_user_path() {
    let (_dir, db) = open_test_vault();
    let id = item_in(&db, None);
    let live = write(&db, |tx| trash::delete_permanently(tx, &[item_target(&id)]));
    assert!(matches!(live, Err(HaexError::InvalidInput { reason }) if reason == "not_in_trash"));
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        1
    );
    let missing = write(&db, |tx| {
        trash::delete_permanently(tx, &[item_target("nope")])
    });
    assert!(matches!(missing, Err(HaexError::PasswordsNotFound)));
}

#[test]
fn empty_trash_removes_the_children_and_keeps_the_trash_row() {
    let (_dir, db) = open_test_vault();
    let a = item_in(&db, None);
    let folder = group(&db, "F", None);
    item_in(&db, Some(&folder));
    let keep = item_in(&db, None);
    write(&db, |tx| {
        trash::trash(tx, &[item_target(&a), group_target(&folder)])
    })
    .expect("trash");
    let affected = write(&db, |tx| trash::empty_trash(tx)).expect("empty");
    assert_eq!(affected, 3, "an entry, a folder and the entry in it");
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        1
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = 'trash'"
        ),
        1
    );
    assert_eq!(
        cell(
            &db,
            "SELECT id FROM haex_passwords_item_details WHERE id = ?1",
            &keep
        )
        .as_deref(),
        Some(keep.as_str())
    );
    // Emptying an empty trash is fine.
    assert_eq!(write(&db, |tx| trash::empty_trash(tx)).expect("again"), 0);
}

#[test]
fn the_trash_row_itself_cannot_be_trashed_restored_or_deleted() {
    let (_dir, db) = open_test_vault();
    write(&db, |tx| trash::ensure_trash(tx)).expect("ensure");
    for result in [
        write(&db, |tx| trash::trash(tx, &[group_target("trash")])),
        write(&db, |tx| trash::restore(tx, &[group_target("trash")])),
        write(&db, |tx| {
            trash::delete_permanently(tx, &[group_target("trash")])
        }),
    ] {
        assert!(
            matches!(result, Err(HaexError::InvalidInput { .. })),
            "{result:?}"
        );
    }
    // Ensuring twice is fine and leaves one row.
    write(&db, |tx| trash::ensure_trash(tx)).expect("ensure again");
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = 'trash'"
        ),
        1
    );
}

#[test]
fn a_statement_that_removes_several_rows_leaves_one_marker_per_row() {
    let (_dir, db) = open_test_vault();
    let id = write(&db, |tx| {
        items::create_item(
            tx,
            &ItemInput {
                tags: vec!["a".to_string(), "b".to_string(), "c".to_string()],
                key_values: (1..=3)
                    .map(|n| KeyValueInput {
                        key: format!("k{n}"),
                        value: Some("v".to_string()),
                    })
                    .collect(),
                ..ItemInput::default()
            },
            None,
        )
    })
    .expect("item");
    write(&db, |tx| trash::trash(tx, &[item_target(&id)])).expect("trash");
    write(&db, |tx| trash::delete_permanently(tx, &[item_target(&id)])).expect("delete");
    assert_eq!(markers(&db, "haex_passwords_item_tags"), 3);
    assert_eq!(markers(&db, "haex_passwords_item_key_values"), 3);
    assert_eq!(markers(&db, "haex_passwords_item_details"), 1);
}
