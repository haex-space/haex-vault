//! Reconciling duplicate tags and editing or merging display groups.

use super::*;

#[test]
fn reconcile_keeps_the_smallest_id_and_every_entry_keeps_its_tag() {
    let (_dir, db) = open_test_vault();
    let (a, b, keep, gone) = duplicate_tags(&db);
    let removed = write(&db, |tx| tags::reconcile_tags(tx)).expect("reconcile");
    assert_eq!(removed, 1);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM haex_passwords_tags"), 1);
    assert_eq!(
        count(
            &db,
            &format!("SELECT COUNT(*) FROM haex_passwords_tags WHERE id = '{keep}'")
        ),
        1
    );
    assert_eq!(
        count(
            &db,
            &format!("SELECT COUNT(*) FROM haex_passwords_item_tags WHERE tag_id = '{gone}'")
        ),
        0
    );
    // Both entries have the one tag, the entry that had both links has it once.
    assert_eq!(tag_names_of(&db, &a), vec!["Work".to_string()]);
    assert_eq!(tag_names_of(&db, &b), vec!["Work".to_string()]);
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_passwords_item_tags"),
        2
    );
}

#[test]
fn reconcile_moves_a_link_to_a_derived_id_and_leaves_markers_for_what_it_removed() {
    let (_dir, db) = open_test_vault();
    let (_a, b, keep, _gone) = duplicate_tags(&db);
    write(&db, |tx| tags::reconcile_tags(tx)).expect("reconcile");
    let link_id: String = db
        .with_connection(|c| {
            Ok(c.query_row(
                "SELECT id FROM haex_passwords_item_tags WHERE item_id = ?1",
                params![b],
                |r| r.get(0),
            )?)
        })
        .expect("link");
    assert_eq!(
        link_id,
        super::super::ids::item_tag_id(&b, &keep).to_string()
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_deleted_rows WHERE table_name = 'haex_passwords_tags' AND haex_hlc_no_sync IS NOT NULL"),
        1
    );
    assert_eq!(
        count(&db, "SELECT COUNT(*) FROM haex_deleted_rows WHERE table_name = 'haex_passwords_item_tags' AND haex_hlc_no_sync IS NOT NULL"),
        2,
        "each link that moved or was dropped has a marker of its own"
    );
}

#[test]
fn reconcile_is_idempotent_and_leaves_distinct_tags_alone() {
    let (_dir, db) = open_test_vault();
    item_with(&db, &["alpha", "beta"]);
    assert_eq!(write(&db, |tx| tags::reconcile_tags(tx)).expect("none"), 0);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM haex_passwords_tags"), 2);
    let (_a, _b, _keep, _gone) = duplicate_tags(&db);
    assert_eq!(write(&db, |tx| tags::reconcile_tags(tx)).expect("first"), 1);
    assert_eq!(
        write(&db, |tx| tags::reconcile_tags(tx)).expect("second"),
        0
    );
    assert_eq!(count(&db, "SELECT COUNT(*) FROM haex_passwords_tags"), 3);
}

#[test]
fn editing_or_deleting_a_display_group_updates_every_tag_id() {
    let (_dir, db) = open_test_vault();
    let (a, b, first, second) = duplicate_tags(&db);
    let ids = vec![first.clone(), second.clone()];

    write(&db, |tx| tags::rename_tags(tx, &ids, "Profession")).expect("rename group");
    assert_eq!(name_of_tag(&db, &first), "Profession");
    assert_eq!(name_of_tag(&db, &second), "Profession");
    write(&db, |tx| tags::set_colors(tx, &ids, Some("#336699"))).expect("color group");
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_tags WHERE color = '#336699'"
        ),
        2
    );

    write(&db, |tx| tags::delete_tags(tx, &ids)).expect("delete group");
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_tags WHERE id IN ('tag-aaa', 'tag-zzz')"
        ),
        0
    );
    let links =
        format!("SELECT COUNT(*) FROM haex_passwords_item_tags WHERE item_id IN ('{a}', '{b}')");
    assert_eq!(count(&db, &links), 0);
}

#[test]
fn merging_a_display_group_removes_all_source_ids_and_moves_all_links() {
    let (_dir, db) = open_test_vault();
    let (a, b, first, second) = duplicate_tags(&db);
    let target = write(&db, |tx| tags::get_or_create(tx, "Personal")).expect("target tag");

    write(&db, |tx| {
        tags::merge_tags(
            tx,
            &[first.clone(), second.clone()],
            std::slice::from_ref(&target),
            None,
        )
    })
    .expect("merge duplicate source group");

    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM haex_passwords_tags WHERE name IN ('Work', 'work')"
        ),
        0
    );
    assert_eq!(sorted_names(&db, &a), ["Personal"]);
    assert_eq!(sorted_names(&db, &b), ["Personal"]);
}
