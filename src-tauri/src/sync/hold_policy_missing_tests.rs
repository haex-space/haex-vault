//! Groups for extension tables that are missing or not yet migrated wait, and apply once the
//! table or column exists (spec 017, research R10).

use super::*;

const NOTES: &str =
    "CREATE TABLE t:notes (id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL, body TEXT)";

#[test]
fn rows_before_their_tables_wait_while_core_data_arrives() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    write_thread(&a, "core");

    let received = b.pull_from(&a);
    assert_eq!(threads(&b), 1, "core data in the same pull is applied");
    assert_eq!(
        held(&b),
        vec![(scoped(), HeldReason::MissingTable(t("t:pages")))]
    );
    assert_eq!(received.iter().map(|r| r.held_groups).sum::<usize>(), 1);
    assert!(b
        .replica
        .progress()
        .expect("progress")
        .contains_key(&a.db().device_id()));

    // Progress moved past the group: pulling again brings nothing new and holds nothing twice.
    b.pull_from(&a);
    assert_eq!(held(&b).len(), 1);

    // The migration is a schema-mode write: haex-crdt retries what it holds right after it.
    ddl(&b, PAGES);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE body = 'one'"),
        1
    );
    assert!(held(&b).is_empty(), "released groups are gone");
    assert!(b.db().last_retry().is_some());
}

#[test]
fn a_column_a_later_migration_adds_waits() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&b, PAGES);
    ddl(&a, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    write(
        &a,
        "INSERT INTO t:pages (id, body, tag) VALUES ('p1', 'one', 'red')",
    );

    let received = b.pull_from(&a);
    assert_eq!(
        held(&b),
        vec![(
            scoped(),
            HeldReason::MissingColumn {
                table: t("t:pages"),
                column: "tag".to_owned()
            }
        )]
    );
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);
    assert_eq!(received.iter().map(|r| r.held_groups).sum::<usize>(), 1);

    ddl(&b, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE tag = 'red'"),
        1
    );
    assert!(held(&b).is_empty());
}

#[test]
fn a_delete_marker_for_a_missing_table_waits_and_wins_after_the_table_exists() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    b.pull_from(&a);
    write(&a, "DELETE FROM t:pages WHERE id = 'p1'");

    b.pull_from(&a);
    let reasons: Vec<HeldReason> = held(&b).into_iter().map(|(_, reason)| reason).collect();
    assert_eq!(
        reasons,
        vec![
            HeldReason::MissingTable(t("t:pages")),
            HeldReason::MissingTable(t("t:pages"))
        ]
    );

    ddl(&b, PAGES);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);
    assert!(held(&b).is_empty());
}

#[test]
fn later_groups_of_an_extension_queue_behind_a_held_one() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&a, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    ddl(&b, PAGES);
    write(
        &a,
        "INSERT INTO t:pages (id, body, tag) VALUES ('p1', 'one', 'red')",
    );
    b.pull_from(&a);
    // A later change without the new column must not overtake the held insert.
    write(&a, "UPDATE t:pages SET body = 'two' WHERE id = 'p1'");
    b.pull_from(&a);
    assert_eq!(
        held(&b),
        vec![
            (
                scoped(),
                HeldReason::MissingColumn {
                    table: t("t:pages"),
                    column: "tag".to_owned()
                }
            ),
            (scoped(), HeldReason::AfterHeld),
        ]
    );

    ddl(&b, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    assert!(held(&b).is_empty());
    assert_eq!(
        count(
            &b,
            "SELECT COUNT(*) FROM t:pages WHERE body = 'two' AND tag = 'red'"
        ),
        1
    );
}

#[test]
fn a_pull_after_the_migration_applies_new_groups_directly() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    b.pull_from(&a);
    ddl(&b, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p2', 'two')");

    b.pull_from(&a);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 2);
    assert!(held(&b).is_empty());
}

#[test]
fn an_unknown_table_without_extension_prefix_still_aborts() {
    let b = Device::new();
    let (origin, change) = foreign_change("no_prefix_here");
    let result = Inbox::new().receive(&b.replica, page_with(change));
    assert!(matches!(result, Err(InboundError::UnknownTable(_))));
    assert!(!b
        .replica
        .progress()
        .expect("progress")
        .contains_key(&origin));
    assert!(held(&b).is_empty());
}

#[test]
fn a_device_local_extension_table_on_the_wire_is_a_protocol_error() {
    let b = Device::new();
    let table = t("t:cache_no_sync");
    let (origin, change) = foreign_change(&table);
    let result = Inbox::new().receive(&b.replica, page_with(change));
    assert!(matches!(result, Err(InboundError::DeviceLocalTable(name)) if name == table));
    assert!(!b
        .replica
        .progress()
        .expect("progress")
        .contains_key(&origin));
}

/// The row of a note whose title came in another group than its body.
fn split_note(a: &Device) {
    write(
        a,
        "INSERT INTO t:notes (id, title, body) VALUES ('n1', 'first', 'text')",
    );
    // B does not have the new column yet: the group that sets title with it waits, and the first
    // group then carries only the body.
    ddl(a, "ALTER TABLE t:notes ADD COLUMN tag TEXT");
    write(
        a,
        "UPDATE t:notes SET title = 'second', tag = 'x' WHERE id = 'n1'",
    );
    write_thread(a, "core");
}

const COMPLETE_NOTE: &str = "SELECT COUNT(*) FROM t:notes \
                             WHERE title = 'second' AND tag = 'x' AND body = 'text'";

#[test]
fn a_row_completed_by_a_held_group_waits_whole_while_core_data_arrives() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, NOTES);
    ddl(&b, NOTES);
    split_note(&a);

    b.pull_from(&a);
    assert_eq!(threads(&b), 1, "core data in the same pull is applied");
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:notes"), 0);
    assert_eq!(held(&b).len(), 2, "both groups of the row wait");

    b.pull_from(&a);
    ddl(&b, "ALTER TABLE t:notes ADD COLUMN tag TEXT");
    assert_eq!(count(&b, COMPLETE_NOTE), 1);
    assert!(held(&b).is_empty());
}

#[test]
fn a_row_held_on_an_earlier_page_waits_with_the_group_that_completes_it() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, NOTES);
    ddl(&b, NOTES);
    split_note(&a);

    // One change per page: the first group is on its own page before the second one waits.
    let received = b.try_pull_from(&a, 1).expect("pull");
    assert!(received.len() > 2, "the groups came on separate pages");
    assert_eq!(threads(&b), 1);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:notes"), 0);
    assert_eq!(held(&b).len(), 2, "the first group waits with the row");

    ddl(&b, "ALTER TABLE t:notes ADD COLUMN tag TEXT");
    assert_eq!(count(&b, COMPLETE_NOTE), 1);
    assert!(held(&b).is_empty());
}

#[test]
fn groups_that_only_together_make_a_row_apply_together() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, NOTES);
    write(
        &a,
        "INSERT INTO t:notes (id, title, body) VALUES ('n1', 'first', 'text')",
    );
    write(&a, "UPDATE t:notes SET title = 'second' WHERE id = 'n1'");

    b.pull_from(&a);
    assert_eq!(held(&b).len(), 2);

    ddl(&b, NOTES);
    assert_eq!(
        count(
            &b,
            "SELECT COUNT(*) FROM t:notes WHERE title = 'second' AND body = 'text'"
        ),
        1
    );
    assert!(held(&b).is_empty());
}
