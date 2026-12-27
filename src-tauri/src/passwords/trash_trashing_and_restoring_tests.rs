//! Moving entries and folders to the trash and restoring them.

use super::*;

#[test]
fn trashing_creates_the_trash_row_and_remembers_the_folder() {
    let (_dir, db) = open_test_vault();
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = 'trash'"
        ),
        0
    );
    let folder = group(&db, "Work", None);
    let in_folder = item_in(&db, Some(&folder));
    let at_root = item_in(&db, None);
    let affected = write(&db, |tx| {
        trash::trash(tx, &[item_target(&in_folder), item_target(&at_root)])
    })
    .expect("trash");
    assert_eq!(affected, 2);
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = 'trash' AND name IS NULL AND parent_id IS NULL"
        ),
        1
    );
    let sql = "SELECT group_id FROM haex_passwords_group_items WHERE item_id = ?1";
    let from = "SELECT trashed_from_group_id FROM haex_passwords_group_items WHERE item_id = ?1";
    assert_eq!(cell(&db, sql, &in_folder).as_deref(), Some("trash"));
    assert_eq!(
        cell(&db, from, &in_folder).as_deref(),
        Some(folder.as_str())
    );
    assert_eq!(cell(&db, sql, &at_root).as_deref(), Some("trash"));
    assert_eq!(cell(&db, from, &at_root), None, "the root has no origin");
    // The data is intact: trashing does not delete.
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        2
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_key_values"),
        2
    );
}

#[test]
fn a_folder_goes_to_the_trash_with_its_structure_and_remembers_its_parent() {
    let (_dir, db) = open_test_vault();
    let top = group(&db, "Top", None);
    let child = group(&db, "Child", Some(&top));
    let inner = item_in(&db, Some(&child));
    write(&db, |tx| trash::trash(tx, &[group_target(&top)])).expect("trash");
    let parent = "SELECT parent_id FROM haex_passwords_groups WHERE id = ?1";
    let from = "SELECT trashed_from_parent_id FROM haex_passwords_groups WHERE id = ?1";
    assert_eq!(cell(&db, parent, &top).as_deref(), Some("trash"));
    assert_eq!(cell(&db, from, &top), None, "the top level has no origin");
    assert_eq!(
        cell(&db, parent, &child).as_deref(),
        Some(top.as_str()),
        "structure kept"
    );
    assert_eq!(
        cell(&db, from, &child),
        None,
        "only the folder deleted directly has an origin"
    );
    assert_eq!(
        cell(
            &db,
            "SELECT group_id FROM haex_passwords_group_items WHERE item_id = ?1",
            &inner
        )
        .as_deref(),
        Some(child.as_str())
    );
    // A nested folder remembers its parent.
    let (a, b) = (group(&db, "A", None), group(&db, "B", None));
    let nested = group(&db, "Nested", Some(&a));
    write(&db, |tx| trash::trash(tx, &[group_target(&nested)])).expect("trash nested");
    assert_eq!(cell(&db, from, &nested).as_deref(), Some(a.as_str()));
    let _ = b;
}

#[test]
fn restore_returns_the_entry_to_its_folder_or_the_root() {
    let (_dir, db) = open_test_vault();
    let folder = group(&db, "Work", None);
    let id = item_in(&db, Some(&folder));
    write(&db, |tx| trash::trash(tx, &[item_target(&id)])).expect("trash");
    write(&db, |tx| trash::restore(tx, &[item_target(&id)])).expect("restore");
    let sql = "SELECT group_id FROM haex_passwords_group_items WHERE item_id = ?1";
    assert_eq!(cell(&db, sql, &id).as_deref(), Some(folder.as_str()));
    assert_eq!(
        cell(
            &db,
            "SELECT trashed_from_group_id FROM haex_passwords_group_items WHERE item_id = ?1",
            &id
        ),
        None,
        "the origin is cleared"
    );
    // The folder is gone meanwhile: the root.
    write(&db, |tx| trash::trash(tx, &[item_target(&id)])).expect("trash again");
    db.with_connection(|c| {
        c.execute_batch("PRAGMA foreign_keys = OFF")?;
        c.execute(
            "DELETE FROM haex_passwords_groups WHERE id = ?1",
            params![folder],
        )?;
        c.execute_batch("PRAGMA foreign_keys = ON")?;
        Ok(())
    })
    .expect("folder removed elsewhere");
    write(&db, |tx| trash::restore(tx, &[item_target(&id)])).expect("restore");
    assert_eq!(cell(&db, sql, &id), None, "at the root");
}

#[test]
fn restore_puts_an_entry_of_a_trashed_folder_at_the_root_and_a_folder_back_under_its_parent() {
    let (_dir, db) = open_test_vault();
    let top = group(&db, "Top", None);
    let sub = group(&db, "Sub", Some(&top));
    let inner = item_in(&db, Some(&sub));
    write(&db, |tx| trash::trash(tx, &[group_target(&sub)])).expect("trash sub");
    // The entry lies in the trashed folder, which is not restored: restoring it goes to the root.
    write(&db, |tx| trash::restore(tx, &[item_target(&inner)])).expect("restore entry");
    assert_eq!(
        cell(
            &db,
            "SELECT group_id FROM haex_passwords_group_items WHERE item_id = ?1",
            &inner
        ),
        None
    );
    // The folder returns under its old parent.
    write(&db, |tx| trash::restore(tx, &[group_target(&sub)])).expect("restore folder");
    assert_eq!(
        cell(
            &db,
            "SELECT parent_id FROM haex_passwords_groups WHERE id = ?1",
            &sub
        )
        .as_deref(),
        Some(top.as_str())
    );
}

#[test]
fn trashing_what_is_already_in_the_trash_deletes_it_for_good() {
    let (_dir, db) = open_test_vault();
    let id = item_in(&db, None);
    write(&db, |tx| trash::trash(tx, &[item_target(&id)])).expect("first");
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        1
    );
    write(&db, |tx| trash::trash(tx, &[item_target(&id)])).expect("second");
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        0
    );
}

#[test]
fn a_selected_folder_takes_what_is_selected_inside_it_along() {
    let (_dir, db) = open_test_vault();
    let folder = group(&db, "Work", None);
    let sub = group(&db, "Sub", Some(&folder));
    let id = item_in(&db, Some(&sub));
    let targets = [group_target(&folder), group_target(&sub), item_target(&id)];
    let parent = "SELECT parent_id FROM haex_passwords_groups WHERE id = ?1";
    let place = "SELECT group_id FROM haex_passwords_group_items WHERE item_id = ?1";
    let affected = write(&db, |tx| trash::trash(tx, &targets)).expect("trash");
    assert_eq!(affected, 1);
    assert_eq!(cell(&db, place, &id).as_deref(), Some(sub.as_str()));
    // Restoring the same selection does not pull the inner ones out either.
    let targets = [item_target(&id), group_target(&sub), group_target(&folder)];
    write(&db, |tx| trash::restore(tx, &targets)).expect("restore");
    assert_eq!(cell(&db, place, &id).as_deref(), Some(sub.as_str()));
    assert_eq!(cell(&db, parent, &sub).as_deref(), Some(folder.as_str()));
    // A move keeps the structure as well.
    let other = group(&db, "Other", None);
    write(&db, |tx| groups::move_targets(tx, &targets, Some(&other))).expect("move");
    assert_eq!(cell(&db, place, &id).as_deref(), Some(sub.as_str()));
    assert_eq!(cell(&db, parent, &folder).as_deref(), Some(other.as_str()));
}
