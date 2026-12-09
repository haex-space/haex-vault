//! Copy options, trash handling, skipped sources and the single transaction.

use super::*;

#[test]
fn the_history_is_taken_on_request() {
    let (_dir, db) = open_test_vault();
    let original = full_item(&db, "Mail", None);
    write(&db, |tx| {
        tx.execute(
            "UPDATE haex_passwords_item_details SET password = 'neu', updated_at = '9' WHERE id = ?1",
            params![original],
        )?;
        super::super::snapshots::take_snapshot(tx, &original)?;
        Ok(())
    })
    .expect("second state");
    let mut with_history = suffix();
    with_history.history = true;
    write(&db, |tx| {
        copy(tx, &[item_target(&original)], None, &with_history)
    })
    .expect("copy");
    let copy_id = copy_ids(&db, &original).remove(0);
    // Two states of the original plus the copy's own on top.
    assert_eq!(
        count(
            &db,
            &format!(
                "SELECT COUNT(*) FROM haex_passwords_item_snapshots WHERE item_id = '{copy_id}'"
            )
        ),
        3
    );
}

#[test]
fn username_and_password_can_point_at_the_original_and_an_empty_value_stays_empty() {
    let (_dir, db) = open_test_vault();
    let original = full_item(&db, "Mail", None);
    let empty = write(&db, |tx| {
        items::create_item(tx, &ItemInput::default(), None)
    })
    .expect("empty");
    let mut by_reference = suffix();
    by_reference.username_as_reference = true;
    by_reference.password_as_reference = true;
    write(&db, |tx| {
        copy(
            tx,
            &[item_target(&original), item_target(&empty)],
            None,
            &by_reference,
        )
    })
    .expect("copy");
    let copied = |source: &str, column: &str| {
        db.with_connection(|c| {
            Ok(c.query_row(
                &format!(
                    "SELECT {column} FROM haex_passwords_item_details \
                     WHERE id NOT IN (?1, ?2) AND IFNULL(title, '') LIKE ?3"
                ),
                params![original, empty, source],
                |r| r.get::<_, Option<String>>(0),
            )?)
        })
        .expect("copied")
    };
    assert_eq!(
        copied("Mail%", "password").as_deref(),
        Some(format!("{{${original}:password}}").as_str())
    );
    assert_eq!(
        copied("Mail%", "username").as_deref(),
        Some(format!("{{${original}:username}}").as_str())
    );
    assert_eq!(copied(" – Kopie", "password"), None);
}

#[test]
fn the_trash_is_no_target() {
    let (_dir, db) = open_test_vault();
    let original = full_item(&db, "Mail", None);
    write(&db, |tx| trash::ensure_trash(tx)).expect("trash");
    let into_trash = write(&db, |tx| {
        copy(tx, &[item_target(&original)], Some("trash"), &suffix())
    });
    assert!(matches!(into_trash, Err(HaexError::PasswordsIntoTrash)));
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        1,
        "nothing was copied"
    );
}

#[test]
fn a_missing_or_trashed_source_is_skipped_and_counted() {
    let (_dir, db) = open_test_vault();
    let live = full_item(&db, "Live", None);
    let trashed = full_item(&db, "Old", None);
    write(&db, |tx| trash::trash(tx, &[item_target(&trashed)])).expect("trash");
    let report = write(&db, |tx| {
        copy(
            tx,
            &[
                item_target(&live),
                item_target(&trashed),
                item_target("00000000-0000-4000-8000-000000000000"),
                group_target("gone"),
            ],
            None,
            &suffix(),
        )
    })
    .expect("copy");
    assert_eq!(report.items_created, 1);
    assert_eq!(report.skipped_missing, 3);
}

#[test]
fn a_copy_of_hundreds_of_entries_is_one_transaction() {
    let (_dir, db) = open_test_vault();
    let folder = write(&db, |tx| {
        groups::create_group(tx, "Viele", None, None, None, None)
    })
    .expect("folder");
    write(&db, |tx| {
        for i in 0..300 {
            items::create_item(
                tx,
                &ItemInput {
                    title: Some(format!("E{i}")),
                    ..ItemInput::default()
                },
                Some(&folder),
            )?;
        }
        Ok(())
    })
    .expect("seed");
    let before = count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details");
    // A failure after the copy work rolls back everything it did.
    let result: crate::error::Result<()> = write(&db, |tx| {
        copy(tx, &[group_target(&folder)], None, &suffix())?;
        Err(HaexError::InvalidInput {
            reason: "late".to_string(),
        })
    });
    assert!(result.is_err());
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_details"),
        before
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE name = 'Viele – Kopie'"
        ),
        0
    );
    let report = write(&db, |tx| {
        copy(tx, &[group_target(&folder)], None, &suffix())
    })
    .expect("copy");
    assert_eq!(report.items_created, 300);
}
