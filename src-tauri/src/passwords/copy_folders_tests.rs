//! Copying folders with their subfolders, entries and attachments.

use super::*;

#[test]
fn a_folder_is_copied_with_every_subfolder_and_entry_and_attachments_share_the_binary() {
    let (_dir, db) = open_test_vault();
    let work = write(&db, |tx| {
        groups::create_group(tx, "Arbeit", None, None, None, None)
    })
    .expect("work");
    let servers = write(&db, |tx| {
        groups::create_group(tx, "Server", None, None, None, Some(&work))
    })
    .expect("servers");
    let mail = full_item(&db, "Mail", Some(&work));
    full_item(&db, "Db", Some(&servers));
    write(&db, |tx| {
        binaries::add_bytes(tx, &mail, "file.txt", b"attachment bytes")?;
        Ok(())
    })
    .expect("attach");
    let target = write(&db, |tx| {
        groups::create_group(tx, "Ziel", None, None, None, None)
    })
    .expect("target");
    let binaries_before = count(&db, "SELECT COUNT(*) FROM haex_passwords_binaries");
    let report = write(&db, |tx| {
        copy(tx, &[group_target(&work)], Some(&target), &suffix())
    })
    .expect("copy");
    assert_eq!(report.groups_created, 2);
    assert_eq!(report.items_created, 2);
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE name = 'Arbeit – Kopie'"
        ),
        1
    );
    // The subfolder keeps its name and sits below the copy.
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups c JOIN haex_passwords_groups p \
             ON c.parent_id = p.id WHERE c.name = 'Server' AND p.name = 'Arbeit – Kopie'"
        ),
        1
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_binaries"),
        2
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_binaries"),
        binaries_before,
        "the binary is stored once"
    );
    // The original is unchanged.
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE name = 'Arbeit'"
        ),
        1
    );
}

#[test]
fn folders_without_a_name_and_a_parent_loop_are_copied_as_they_are() {
    let (_dir, db) = open_test_vault();
    let root = write(&db, |tx| {
        groups::create_group(tx, "Import", None, None, None, None)
    })
    .expect("root");
    // An unnamed KeePass group and a folder from another device without a name.
    let empty = write(&db, |tx| {
        groups::insert_group_row(tx, Some(""), None, None, None, Some(&root))
    })
    .expect("empty");
    write(&db, |tx| {
        groups::insert_group_row(tx, None, None, None, None, Some(&empty))
    })
    .expect("null");
    write(&db, |tx| {
        groups::insert_group_row(tx, Some("  Work "), None, None, None, Some(&root))
    })
    .expect("spaces");
    let report = write(&db, |tx| copy(tx, &[group_target(&root)], None, &suffix())).expect("copy");
    assert_eq!(report.groups_created, 4);
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE name = ''"
        ),
        2
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE name IS NULL"
        ),
        2
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE name = '  Work '"
        ),
        2
    );

    // Two folders that are each other's parent (concurrent moves): the copy ends.
    let a = write(&db, |tx| {
        groups::create_group(tx, "A", None, None, None, None)
    })
    .expect("a");
    let b = write(&db, |tx| {
        groups::create_group(tx, "B", None, None, None, Some(&a))
    })
    .expect("b");
    write(&db, |tx| {
        tx.execute(
            "UPDATE haex_passwords_groups SET parent_id = ?1 WHERE id = ?2",
            params![b, a],
        )?;
        Ok(())
    })
    .expect("loop");
    let report =
        write(&db, |tx| copy(tx, &[group_target(&a)], None, &suffix())).expect("copy loop");
    assert_eq!(report.groups_created, 2);

    // Both selected: they lie in each other, and one of them stands for the two.
    let both = [group_target(&a), group_target(&b)];
    let report = write(&db, |tx| copy(tx, &both, None, &suffix())).expect("copy both");
    assert_eq!(report.groups_created, 2);
    write(&db, |tx| groups::move_targets(tx, &both, None)).expect("move both");
    let top = format!(
        "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = '{a}' AND parent_id IS NULL"
    );
    assert_eq!(count(&db, &top), 1, "the move to the top breaks the loop");
}

#[test]
fn what_is_selected_inside_a_selected_folder_is_copied_once() {
    let (_dir, db) = open_test_vault();
    let folder = write(&db, |tx| {
        groups::create_group(tx, "Work", None, None, None, None)
    })
    .expect("folder");
    let id = write(&db, |tx| {
        items::create_item(tx, &ItemInput::default(), Some(&folder))
    })
    .expect("item");
    let report = write(&db, |tx| {
        copy(
            tx,
            &[item_target(&id), group_target(&folder)],
            None,
            &suffix(),
        )
    })
    .expect("copy");
    assert_eq!((report.groups_created, report.items_created), (1, 1));
}
