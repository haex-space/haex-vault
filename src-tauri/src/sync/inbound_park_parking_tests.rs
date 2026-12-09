//! Parking groups for extension tables that are missing or not yet migrated.

use super::*;

#[test]
fn rows_before_their_tables_are_parked_while_core_data_arrives() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    write_thread(&a, "core");

    let received = b.pull_from(&a);
    assert_eq!(threads(&b), 1, "core data in the same pull is applied");
    assert_eq!(
        parked(&b),
        vec![(own().to_string(), MISSING_TABLE.to_owned())]
    );
    assert_eq!(received.iter().map(|r| r.parked_groups).sum::<usize>(), 1);
    assert!(b
        .replica
        .progress()
        .expect("progress")
        .contains_key(&a.db().device_id()));

    // Progress moved past the group: pulling again brings nothing new and parks nothing twice.
    b.pull_from(&a);
    assert_eq!(parked(&b).len(), 1);

    ddl(&b, PAGES);
    let replayed = replay_ready(b.db(), &|| false).expect("replay");
    assert_eq!(replayed.groups, 1);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE body = 'one'"),
        1
    );
    assert!(parked(&b).is_empty(), "replayed groups are deleted");
}

#[test]
fn a_column_a_later_migration_adds_is_parked_and_nothing_is_skipped() {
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
        parked(&b),
        vec![(own().to_string(), MISSING_COLUMN.to_owned())]
    );
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);
    assert!(received.iter().all(|r| r.skipped_unknown_columns == 0));

    ddl(&b, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    replay_ready(b.db(), &|| false).expect("replay");
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE tag = 'red'"),
        1
    );
}

#[test]
fn a_delete_marker_for_a_missing_table_is_parked_and_wins_after_replay() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    b.pull_from(&a);
    write(&a, "DELETE FROM t:pages WHERE id = 'p1'");

    b.pull_from(&a);
    let reasons: Vec<String> = parked(&b).into_iter().map(|(_, reason)| reason).collect();
    assert_eq!(reasons, vec![MISSING_TABLE, MISSING_TABLE]);

    ddl(&b, PAGES);
    replay_ready(b.db(), &|| false).expect("replay");
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);
    assert!(parked(&b).is_empty());
}

#[test]
fn later_groups_of_an_extension_queue_behind_a_parked_one() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&a, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    ddl(&b, PAGES);
    write(
        &a,
        "INSERT INTO t:pages (id, body, tag) VALUES ('p1', 'one', 'red')",
    );
    b.pull_from(&a);
    // A later change without the new column must not overtake the parked insert.
    write(&a, "UPDATE t:pages SET body = 'two' WHERE id = 'p1'");
    b.pull_from(&a);
    assert_eq!(
        parked(&b),
        vec![
            (own().to_string(), MISSING_COLUMN.to_owned()),
            (own().to_string(), AFTER_PARKED.to_owned()),
        ]
    );

    ddl(&b, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    let replayed = replay_ready(b.db(), &|| false).expect("replay");
    assert_eq!(replayed.groups, 2);
    assert_eq!(
        count(
            &b,
            "SELECT COUNT(*) FROM t:pages WHERE body = 'two' AND tag = 'red'"
        ),
        1
    );
}

#[test]
fn a_pull_replays_what_became_ready_meanwhile() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    b.pull_from(&a);
    ddl(&b, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p2', 'two')");

    b.pull_from(&a);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 2);
    assert!(parked(&b).is_empty());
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
    assert!(parked(&b).is_empty());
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
