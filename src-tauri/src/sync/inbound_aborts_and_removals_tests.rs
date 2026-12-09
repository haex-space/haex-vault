//! Pulls that abort and changes from removed devices.

use super::*;

#[test]
fn a_table_this_device_does_not_sync_aborts_without_progress() {
    let b = Device::new();
    for table in ["no_such_table", "haex_maintenance_no_sync"] {
        let (origin, change) = foreign_change(table);
        let result = Inbox::new().receive(&b.replica, page_with(change));
        assert!(matches!(result, Err(InboundError::UnknownTable(t)) if t == table));
        assert!(!b
            .replica
            .progress()
            .expect("progress")
            .contains_key(&origin));
    }
}

#[test]
fn a_group_over_the_transaction_limit_aborts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let small = Replica::new(std::sync::Arc::new(open_vault_with_limit(dir.path(), 2)));
    let (origin, mut change) = foreign_change("chat_threads");
    change.value = r#""four""#.to_string();
    let result = Inbox::new().receive(&small, page_with(change));
    assert!(matches!(
        result,
        Err(InboundError::GroupTooLarge { bytes: 4, limit: 2 })
    ));
    assert!(!small.progress().expect("progress").contains_key(&origin));
}

#[test]
fn a_removed_device_is_rejected_beyond_its_limit_and_progress_moves_on() {
    let (a, b) = (Device::new(), Device::new());
    write_thread(&a, "before", "kept");
    let limit = query::read(a.db(), |r| {
        r.query_row(
            "SELECT haex_hlc_no_sync FROM chat_threads WHERE id = 'before'",
            &[],
            |row| row.get::<_, String>(0),
        )
        .map(|hlc| hlc.expect("row"))
    })
    .expect("limit");
    write_thread(&a, "after", "rejected");
    remove_on(&b, a.db().device_id(), &limit);

    let received = b.pull_from(&a);

    assert_eq!(title(&b, "before").as_deref(), Some("kept"));
    assert_eq!(title(&b, "after"), None);
    assert_eq!(received.iter().map(|r| r.rejected_groups).sum::<usize>(), 1);
    assert!(!progress::has_more(
        &a.replica.progress().expect("a"),
        &b.replica.progress().expect("b")
    ));
}

#[test]
fn a_removal_in_a_list_that_lost_the_tie_break_does_not_reject_changes() {
    // Two main devices removed each other: `b` holds both lists of the same
    // generation, and the one removing `a` lost (FR-043).
    let (a, b) = (Device::new(), Device::new());
    write_thread(&a, "before", "kept");
    let limit = query::read(a.db(), |r| {
        r.query_row(
            "SELECT haex_hlc_no_sync FROM chat_threads WHERE id = 'before'",
            &[],
            |row| row.get::<_, String>(0),
        )
        .map(|hlc| hlc.expect("row"))
    })
    .expect("limit");
    write_thread(&a, "after", "kept too");
    fork_on(&b, a.db().device_id(), &limit);

    let received = b.pull_from(&a);

    assert_eq!(title(&b, "after").as_deref(), Some("kept too"));
    assert_eq!(received.iter().map(|r| r.rejected_groups).sum::<usize>(), 0);
}
