//! Copying one password entry by its exact title or with a suffix.

use super::*;

#[test]
fn a_single_entry_takes_the_exact_title_and_every_field_by_value() {
    let (_dir, db) = open_test_vault();
    let original = full_item(&db, "Mail", None);
    let report = write(&db, |tx| {
        copy(
            tx,
            &[item_target(&original)],
            None,
            &options(CopyTitle::Exact("Mail – Kopie".to_string())),
        )
    })
    .expect("copy");
    assert_eq!(
        report,
        CopyReport {
            items_created: 1,
            ..CopyReport::default()
        }
    );
    let copy_id = copy_ids(&db, &original).remove(0);
    let sql =
        |column: &str| format!("SELECT {column} FROM haex_passwords_item_details WHERE id = ?1");
    assert_eq!(
        text(&db, &sql("title"), &copy_id).as_deref(),
        Some("Mail – Kopie")
    );
    for column in [
        "username",
        "password",
        "url",
        "note",
        "otp_secret",
        "expires_at",
        "icon",
        "color",
        "autofill_aliases",
    ] {
        assert_eq!(
            text(&db, &sql(column), &copy_id),
            text(&db, &sql(column), &original),
            "{column}"
        );
    }
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_tags"),
        2,
        "the copy carries the tag too"
    );
    assert_eq!(
        text(
            &db,
            "SELECT value FROM haex_passwords_item_key_values WHERE item_id = ?1",
            &copy_id
        )
        .as_deref(),
        Some("1234")
    );
    // Without the history the copy has one state of its own.
    assert_eq!(
        count(
            &db,
            &format!(
                "SELECT COUNT(*) FROM haex_passwords_item_snapshots WHERE item_id = '{copy_id}'"
            )
        ),
        1
    );
}

#[test]
fn a_suffix_copy_preserves_whitespace_in_the_original_title() {
    let (_dir, db) = open_test_vault();
    let original = full_item(&db, "  Mail  ", None);
    write(&db, |tx| {
        copy(tx, &[item_target(&original)], None, &suffix())
    })
    .expect("copy");

    let copy_id = copy_ids(&db, &original).remove(0);
    assert_eq!(
        text(
            &db,
            "SELECT title FROM haex_passwords_item_details WHERE id = ?1",
            &copy_id
        )
        .as_deref(),
        Some("  Mail   – Kopie")
    );
}

#[test]
fn an_exact_title_needs_exactly_one_entry() {
    let (_dir, db) = open_test_vault();
    let a = full_item(&db, "A", None);
    let b = full_item(&db, "B", None);
    let folder = write(&db, |tx| {
        groups::create_group(tx, "F", None, None, None, None)
    })
    .expect("folder");
    let exact = options(CopyTitle::Exact("X".to_string()));
    for targets in [
        vec![item_target(&a), item_target(&b)],
        vec![group_target(&folder)],
    ] {
        let result = write(&db, |tx| copy(tx, &targets, None, &exact));
        assert!(
            matches!(&result, Err(HaexError::InvalidInput { reason }) if reason == "options.title"),
            "{result:?}"
        );
    }
}
