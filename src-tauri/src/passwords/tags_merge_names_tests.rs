//! Tag names that are refused and naming the result of a merge.

use super::*;

#[test]
fn a_tag_name_needs_a_character_that_is_not_a_space_wherever_a_tag_is_made() {
    let (_dir, db) = open_test_vault();
    let work = write(&db, |tx| tags::get_or_create(tx, "Work")).expect("work");
    let entry = item_with(&db, &["keep"]);
    let tags_before = count(&db, "SELECT COUNT(*) FROM haex_passwords_tags");

    for blank in ["", " ", "   ", "\t", "\u{a0}"] {
        assert_eq!(
            reason_of(write(&db, |tx| tags::rename_tag(tx, &work, blank))),
            "empty",
            "rename to {blank:?}"
        );
        assert_eq!(
            reason_of(write(&db, |tx| tags::get_or_create(tx, blank))),
            "empty",
            "create {blank:?}"
        );
        assert_eq!(
            reason_of(write(&db, |tx| tags::bulk_set(
                tx,
                std::slice::from_ref(&entry),
                &[blank.to_string()],
                &[]
            ))),
            "empty",
            "bulk tagging with {blank:?}"
        );
        assert_eq!(
            reason_of(write(&db, |tx| tags::set_item_tags(
                tx,
                &entry,
                &[blank.to_string()]
            ))),
            "empty",
            "tags of an entry with {blank:?}"
        );
    }

    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_tags"),
        tags_before,
        "no tag may have been made"
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_tags WHERE trim(name) = ''"
        ),
        0
    );
    assert_eq!(sorted_names(&db, &entry), ["keep"]);
}

#[test]
fn a_merge_can_name_its_result_and_moves_every_entry_to_it() {
    let (_dir, db) = open_test_vault();
    let only_job = item_with(&db, &["Job"]);
    let both = item_with(&db, &["Job", "Arbeit"]);
    let job = tag_id("Job").to_string();
    let arbeit = tag_id("Arbeit").to_string();

    merge_named(&db, &job, &arbeit, "  Beruf ").expect("merge");

    assert_eq!(name_of_tag(&db, &arbeit), "Beruf", "trimmed, on the target");
    assert_eq!(sorted_names(&db, &only_job), ["Beruf"]);
    assert_eq!(sorted_names(&db, &both), ["Beruf"]);
    assert_eq!(tag_count_of(&db, "Job"), 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM haex_passwords_tags"), 1);
}

#[test]
fn the_name_of_the_tag_that_goes_is_free_for_the_result() {
    let (_dir, db) = open_test_vault();
    let entry = item_with(&db, &["Job", "Arbeit"]);
    let job = tag_id("Job").to_string();
    let arbeit = tag_id("Arbeit").to_string();

    // The result takes the name of the source, in another case: the source is gone after the merge.
    merge_named(&db, &job, &arbeit, "JOB").expect("merge");

    assert_eq!(name_of_tag(&db, &arbeit), "JOB");
    assert_eq!(sorted_names(&db, &entry), ["JOB"]);
}

#[test]
fn an_unchanged_or_missing_name_leaves_the_name_of_the_target() {
    let (_dir, db) = open_test_vault();
    item_with(&db, &["Job", "Arbeit", "Home", "Spiel"]);
    let arbeit = tag_id("Arbeit").to_string();

    merge_named(&db, &tag_id("Job").to_string(), &arbeit, " Arbeit ").expect("same name");
    assert_eq!(name_of_tag(&db, &arbeit), "Arbeit");
    merge(&db, &tag_id("Home").to_string(), &arbeit).expect("no name");
    assert_eq!(name_of_tag(&db, &arbeit), "Arbeit");
    // Only a change of case is a change.
    merge_named(&db, &tag_id("Spiel").to_string(), &arbeit, "ARBEIT").expect("case");
    assert_eq!(name_of_tag(&db, &arbeit), "ARBEIT");
}

#[test]
fn a_refused_name_stops_the_merge_before_anything_is_written() {
    let (_dir, db) = open_test_vault();
    let entry = item_with(&db, &["Job", "Arbeit", "Home"]);
    let job = tag_id("Job").to_string();
    let arbeit = tag_id("Arbeit").to_string();
    let tags_before = count(&db, "SELECT COUNT(*) FROM haex_passwords_tags");
    let links_before = count(&db, "SELECT COUNT(*) FROM haex_passwords_item_tags");
    let markers_before = count(&db, "SELECT COUNT(*) FROM haex_deleted_rows");

    // The name of a tag that stays, in another case and in the other form of an umlaut.
    assert_eq!(reason_of(merge_named(&db, &job, &arbeit, "HOME")), "exists");
    assert_eq!(reason_of(merge_named(&db, &job, &arbeit, "")), "empty");
    assert_eq!(reason_of(merge_named(&db, &job, &arbeit, "   ")), "empty");
    assert_eq!(
        reason_of(merge_named(&db, &job, &arbeit, &"x".repeat(65))),
        "too_long"
    );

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
        markers_before
    );
    assert_eq!(name_of_tag(&db, &arbeit), "Arbeit");
    assert_eq!(sorted_names(&db, &entry), ["Arbeit", "Home", "Job"]);
}
