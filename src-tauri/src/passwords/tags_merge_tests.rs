//! Merging one tag into another.

use super::*;

#[test]
fn merge_gives_every_entry_of_the_source_the_target_once_and_removes_the_source() {
    let (_dir, db) = open_test_vault();
    let only_job = item_with(&db, &["Job"]);
    let both = item_with(&db, &["Job", "Arbeit"]);
    let only_work = item_with(&db, &["Arbeit"]);
    let none = item_with(&db, &[]);
    let job = tag_id("Job").to_string();
    let arbeit = tag_id("Arbeit").to_string();

    merge(&db, &job, &arbeit).expect("merge");

    assert_eq!(sorted_names(&db, &only_job), ["Arbeit"]);
    assert_eq!(sorted_names(&db, &both), ["Arbeit"]);
    assert_eq!(sorted_names(&db, &only_work), ["Arbeit"]);
    assert!(tag_names_of(&db, &none).is_empty());
    assert_eq!(tag_count_of(&db, "Job"), 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM haex_passwords_tags"), 1);
    // Three entries carry the target, the one that carried both has a single link.
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_tags"),
        3
    );
    assert_eq!(
        count(
            &db,
            &format!("SELECT COUNT(*) FROM haex_passwords_item_tags WHERE tag_id = '{job}'")
        ),
        0
    );
}

#[test]
fn merge_keeps_name_and_color_of_the_target_and_takes_nothing_from_the_source() {
    let (_dir, db) = open_test_vault();
    item_with(&db, &["Job", "Arbeit"]);
    let job = tag_id("Job").to_string();
    let arbeit = tag_id("Arbeit").to_string();
    write(&db, |tx| tags::set_color(tx, &job, Some("#aa0000"))).expect("source color");

    merge(&db, &job, &arbeit).expect("merge");

    let (name, color): (String, Option<String>) = db
        .with_connection(|c| {
            Ok(c.query_row(
                "SELECT name, color FROM haex_passwords_tags WHERE id = ?1",
                params![arbeit],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
        .expect("target");
    assert_eq!(name, "Arbeit");
    assert_eq!(
        color, None,
        "the source's color must not move to the target"
    );
}

#[test]
fn merging_a_tag_without_entries_removes_it() {
    let (_dir, db) = open_test_vault();
    let used = item_with(&db, &["Arbeit"]);
    let unused = write(&db, |tx| tags::get_or_create(tx, "Job")).expect("unused");
    let arbeit = tag_id("Arbeit").to_string();

    merge(&db, &unused, &arbeit).expect("merge");

    assert_eq!(tag_count_of(&db, "Job"), 0);
    assert_eq!(sorted_names(&db, &used), ["Arbeit"]);
}

#[test]
fn merge_moves_many_links_in_one_call() {
    let (_dir, db) = open_test_vault();
    let items: Vec<String> = (0..200).map(|_| item_with(&db, &["Job"])).collect();
    item_with(&db, &["Arbeit"]);
    let job = tag_id("Job").to_string();
    let arbeit = tag_id("Arbeit").to_string();

    merge(&db, &job, &arbeit).expect("merge");

    assert_eq!(
        count(
            &db,
            &format!("SELECT COUNT(*) FROM haex_passwords_item_tags WHERE tag_id = '{arbeit}'")
        ),
        201
    );
    assert_eq!(sorted_names(&db, &items[199]), ["Arbeit"]);
}

#[test]
fn a_refused_merge_changes_nothing() {
    let (_dir, db) = open_test_vault();
    let a = item_with(&db, &["Job", "Arbeit"]);
    let job = tag_id("Job").to_string();
    let arbeit = tag_id("Arbeit").to_string();
    let tags_before = count(&db, "SELECT COUNT(*) FROM haex_passwords_tags");
    let links_before = count(&db, "SELECT COUNT(*) FROM haex_passwords_item_tags");
    let markers_before = count(&db, "SELECT COUNT(*) FROM haex_deleted_rows");

    assert_eq!(reason_of(merge(&db, &job, &job)), "same");
    assert!(matches!(
        merge(&db, "nope", &arbeit),
        Err(HaexError::PasswordsNotFound)
    ));
    assert!(matches!(
        merge(&db, &job, "nope"),
        Err(HaexError::PasswordsNotFound)
    ));

    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_tags"),
        tags_before
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_tags"),
        links_before
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_deleted_rows"),
        markers_before,
        "a refusal must not leave a delete marker"
    );
    assert_eq!(sorted_names(&db, &a), ["Arbeit", "Job"]);
}

#[test]
fn merging_the_same_source_twice_finds_nothing_the_second_time() {
    let (_dir, db) = open_test_vault();
    item_with(&db, &["Job", "Arbeit"]);
    let job = tag_id("Job").to_string();
    let arbeit = tag_id("Arbeit").to_string();
    merge(&db, &job, &arbeit).expect("first");
    assert!(matches!(
        merge(&db, &job, &arbeit),
        Err(HaexError::PasswordsNotFound)
    ));
}

#[test]
fn merge_leaves_a_delete_marker_for_every_removed_row() {
    let (_dir, db) = open_test_vault();
    item_with(&db, &["Job"]);
    item_with(&db, &["Job", "Arbeit"]);
    let job = tag_id("Job").to_string();
    let arbeit = tag_id("Arbeit").to_string();

    merge(&db, &job, &arbeit).expect("merge");

    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_deleted_rows WHERE table_name = 'haex_passwords_tags' AND haex_hlc_no_sync IS NOT NULL"),
        1,
        "the source tag has a marker"
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_deleted_rows WHERE table_name = 'haex_passwords_item_tags' AND haex_hlc_no_sync IS NOT NULL"),
        2,
        "each link of the source has a marker of its own"
    );
}
