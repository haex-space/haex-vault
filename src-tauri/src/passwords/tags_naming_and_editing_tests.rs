//! Tag names, renaming, bulk changes, deleting and colors.

use super::*;

#[test]
fn names_that_differ_in_case_or_umlaut_form_are_one_tag() {
    let (_dir, db) = open_test_vault();
    let first = write(&db, |tx| tags::get_or_create(tx, "Work")).expect("first");
    let second = write(&db, |tx| tags::get_or_create(tx, " work ")).expect("second");
    assert_eq!(first, second);
    assert_eq!(first, tag_id("Work").to_string());
    let composed = write(&db, |tx| tags::get_or_create(tx, "M\u{fc}ller")).expect("composed");
    let decomposed = write(&db, |tx| tags::get_or_create(tx, "Mu\u{308}ller")).expect("decomposed");
    assert_eq!(composed, decomposed);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM haex_passwords_tags"), 2);
    // The spelling of the first creator stays.
    let stored: String = db
        .with_connection(|c| {
            Ok(c.query_row(
                "SELECT name FROM haex_passwords_tags WHERE id = ?1",
                params![first],
                |r| r.get(0),
            )?)
        })
        .expect("name");
    assert_eq!(stored, "Work");
}

#[test]
fn a_tag_name_must_be_neither_empty_nor_long() {
    let (_dir, db) = open_test_vault();
    assert_eq!(
        reason_of(write(&db, |tx| tags::get_or_create(tx, "  "))),
        "empty"
    );
    let long = "x".repeat(65);
    assert_eq!(
        reason_of(write(&db, |tx| tags::get_or_create(tx, &long))),
        "too_long"
    );
    write(&db, |tx| tags::get_or_create(tx, &"x".repeat(64))).expect("64 is fine");
}

#[test]
fn rename_keeps_the_id_and_refuses_a_name_that_exists() {
    let (_dir, db) = open_test_vault();
    let work = write(&db, |tx| tags::get_or_create(tx, "Work")).expect("work");
    let home = write(&db, |tx| tags::get_or_create(tx, "Home")).expect("home");
    let collision = write(&db, |tx| tags::rename_tag(tx, &work, "HOME"));
    assert_eq!(reason_of(collision), "exists");
    assert_eq!(
        reason_of(write(&db, |tx| tags::rename_tag(tx, &work, " "))),
        "empty"
    );
    assert_eq!(
        reason_of(write(&db, |tx| tags::rename_tag(
            tx,
            &work,
            &"y".repeat(65)
        ))),
        "too_long"
    );
    // A change of case on the tag itself is no collision.
    write(&db, |tx| tags::rename_tag(tx, &work, "WORK")).expect("case only");
    write(&db, |tx| tags::rename_tag(tx, &home, "Private")).expect("rename");
    let names: Vec<(String, String)> = db
        .with_connection(|c| {
            let mut stmt = c.prepare("SELECT id, name FROM haex_passwords_tags ORDER BY name")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .expect("tags");
    assert_eq!(
        names,
        vec![
            (home.clone(), "Private".to_string()),
            (work.clone(), "WORK".to_string())
        ]
    );
    // The renamed tag is found under its new name, a new tag under the old one is a new row.
    let again = write(&db, |tx| tags::get_or_create(tx, "private")).expect("lookup");
    assert_eq!(again, home);
    let old_name = write(&db, |tx| tags::get_or_create(tx, "Home")).expect("old name");
    assert_ne!(old_name, home);
    let missing = write(&db, |tx| tags::rename_tag(tx, "nope", "X"));
    assert!(matches!(missing, Err(HaexError::PasswordsNotFound)));
}

#[test]
fn bulk_set_adds_and_removes_on_many_entries() {
    let (_dir, db) = open_test_vault();
    let a = item_with(&db, &["keep", "drop"]);
    let b = item_with(&db, &["drop"]);
    let c = item_with(&db, &[]);
    let changed = write(&db, |tx| {
        tags::bulk_set(
            tx,
            &[a.clone(), b.clone(), c.clone()],
            &["New".to_string(), "keep".to_string()],
            &["DROP".to_string()],
        )
    })
    .expect("bulk");
    assert_eq!(changed, 3);
    let sorted = |id: &str| {
        let mut names = tag_names_of(&db, id);
        names.sort();
        names
    };
    assert_eq!(sorted(&a), ["New", "keep"]);
    assert_eq!(sorted(&b), ["New", "keep"]);
    assert_eq!(sorted(&c), ["New", "keep"]);
    // The same again changes nothing.
    let again = write(&db, |tx| {
        tags::bulk_set(
            tx,
            &[a.clone(), b.clone(), c.clone()],
            &["New".to_string(), "keep".to_string()],
            &["DROP".to_string()],
        )
    })
    .expect("bulk again");
    assert_eq!(again, 0);
    let missing = write(&db, |tx| {
        tags::bulk_set(tx, &["nope".to_string()], &["x".to_string()], &[])
    });
    assert_eq!(reason_of(missing), "target_missing");
}

#[test]
fn delete_removes_the_links_and_then_the_tag() {
    let (_dir, db) = open_test_vault();
    let a = item_with(&db, &["Work", "Home"]);
    let b = item_with(&db, &["Work"]);
    let work = tag_id("Work").to_string();
    write(&db, |tx| tags::delete_tag(tx, &work)).expect("delete");
    assert_eq!(tag_names_of(&db, &a), ["Home"]);
    assert!(tag_names_of(&db, &b).is_empty());
    assert_eq!(count(&db, "SELECT COUNT(*) FROM haex_passwords_tags"), 1);
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_tags"),
        1
    );
    // Every removed row left a delete marker for the sync.
    assert!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_deleted_rows WHERE table_name = 'haex_passwords_item_tags'"
        ) >= 2
    );
    let missing = write(&db, |tx| tags::delete_tag(tx, &work));
    assert!(matches!(missing, Err(HaexError::PasswordsNotFound)));
}

#[test]
fn set_color_changes_only_the_color() {
    let (_dir, db) = open_test_vault();
    let id = write(&db, |tx| tags::get_or_create(tx, "Work")).expect("work");
    write(&db, |tx| tags::set_color(tx, &id, Some("#336699"))).expect("color");
    let color: Option<String> = db
        .with_connection(|c| {
            Ok(c.query_row(
                "SELECT color FROM haex_passwords_tags WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )?)
        })
        .expect("read");
    assert_eq!(color.as_deref(), Some("#336699"));
    write(&db, |tx| tags::set_color(tx, &id, None)).expect("clear");
    let missing = write(&db, |tx| tags::set_color(tx, "nope", None));
    assert!(matches!(missing, Err(HaexError::PasswordsNotFound)));
}
