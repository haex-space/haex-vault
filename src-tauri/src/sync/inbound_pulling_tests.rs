//! Pulling groups of changes from another device and resuming a broken pull.

use super::*;

#[test]
fn created_changed_and_deleted_rows_arrive() {
    let (a, b) = (Device::new(), Device::new());
    write_thread(&a, "t1", "first");
    write_thread(&a, "t2", "second");

    let received = b.pull_from(&a);
    assert_eq!(title(&b, "t1").as_deref(), Some("first"));
    assert!(received.last().expect("pages").done);
    assert!(received[0].tables.contains("chat_threads"));

    write_thread(&a, "t1", "renamed");
    delete_thread(&a, "t2");
    let received = b.pull_from(&a);

    assert_eq!(title(&b, "t1").as_deref(), Some("renamed"));
    assert_eq!(title(&b, "t2"), None);
    assert!(
        received[0].tables.contains("chat_threads"),
        "a delete names the table it deletes from"
    );
}

#[test]
fn after_a_pull_neither_side_sees_more_even_after_device_local_writes() {
    let (a, b) = (Device::new(), Device::new());
    write_thread(&a, "t1", "first");
    b.pull_from(&a);
    a.pull_from(&b);

    a.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO haex_maintenance_no_sync (task) VALUES ('x')",
                &[],
            )?;
            Ok(())
        })
        .expect("device-local write");

    let (pa, pb) = (
        a.replica.progress().expect("a"),
        b.replica.progress().expect("b"),
    );
    assert!(!progress::has_more(&pa, &pb), "b has everything of a");
    assert!(!progress::has_more(&pb, &pa), "a has everything of b");
}

#[test]
fn the_newer_write_to_the_same_field_wins_on_both_devices() {
    let (a, b) = (Device::new(), Device::new());
    write_thread(&a, "t1", "base");
    b.pull_from(&a);

    write_thread(&a, "t1", "from a");
    write_thread(&b, "t1", "from b, later");
    b.pull_from(&a);
    a.pull_from(&b);

    assert_eq!(title(&a, "t1").as_deref(), Some("from b, later"));
    assert_eq!(title(&b, "t1").as_deref(), Some("from b, later"));
}

#[test]
fn device_local_rows_never_travel() {
    let (a, b) = (Device::new(), Device::new());
    a.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO haex_maintenance_no_sync (task) VALUES ('only-a')",
                &[],
            )?;
            Ok(())
        })
        .expect("device-local write");
    write_thread(&a, "t1", "shared");

    b.pull_from(&a);

    let local: i64 = query::read(b.db(), |r| {
        r.query_row(
            "SELECT COUNT(*) FROM haex_maintenance_no_sync WHERE task = 'only-a'",
            &[],
            |row| row.get(0),
        )
        .map(|n| n.unwrap_or(0))
    })
    .expect("count");
    assert_eq!(local, 0);
}

#[test]
fn changes_reach_a_third_device_through_an_intermediate_one() {
    let (a, b, c) = (Device::new(), Device::new(), Device::new());
    write_thread(&a, "t1", "from a");
    b.pull_from(&a);
    c.pull_from(&b);
    assert_eq!(title(&c, "t1").as_deref(), Some("from a"));
    assert_eq!(progress_of(&c, &a), progress_of(&b, &a));

    write_thread(&a, "t2", "later from a");
    let received = c.pull_from(&a);
    assert_eq!(title(&c, "t2").as_deref(), Some("later from a"));
    let delivered: usize = received.iter().map(|r| r.tables.len()).sum();
    assert_eq!(delivered, 1, "only the new change travels");
}

#[test]
fn an_open_group_waits_for_its_last_page() {
    let (a, b) = (Device::new(), Device::new());
    write_thread(&a, "t1", "one group of several cells");
    let theirs = b.replica.progress().expect("progress");
    let mut outbox = serve_pull_with_budget(&a.replica, &theirs, 120).expect("serve");
    let mut inbox = Inbox::new();

    let first = outbox.next_page().expect("first page");
    assert!(first.group_continues);
    let received = inbox.receive(&b.replica, first).expect("first");
    assert!(received.tables.is_empty());
    assert_eq!(title(&b, "t1"), None);
    assert_eq!(progress_of(&b, &a), None, "no progress for an open group");

    while let Some(page) = outbox.next_page() {
        inbox.receive(&b.replica, page).expect("page");
    }
    assert_eq!(
        title(&b, "t1").as_deref(),
        Some("one group of several cells")
    );
    assert!(progress_of(&b, &a).is_some());
}

#[test]
fn a_broken_pull_resumes_after_the_last_complete_group() {
    let (a, b) = (Device::new(), Device::new());
    for i in 0..4 {
        write_thread(&a, &format!("t{i}"), "x");
    }
    let theirs = b.replica.progress().expect("progress");
    let whole = serve_pull_with_budget(&a.replica, &theirs, usize::MAX)
        .expect("serve")
        .next_page()
        .expect("page");
    let first_hlc = &whole.changes[0].hlc;
    let group: usize = whole
        .changes
        .iter()
        .filter(|c| &c.hlc == first_hlc)
        .map(Change::wire_size)
        .sum();
    // One group per page.
    let mut outbox = serve_pull_with_budget(&a.replica, &theirs, group + group / 2).expect("serve");
    let mut inbox = Inbox::new();
    let first = outbox.next_page().expect("page");
    assert!(first.more && !first.group_continues);
    inbox.receive(&b.replica, first).expect("first page");
    let partial = progress_of(&b, &a).expect("progress after the first page");
    drop(outbox);

    b.pull_from(&a);

    for i in 0..4 {
        assert_eq!(title(&b, &format!("t{i}")).as_deref(), Some("x"));
    }
    assert!(progress::is_beyond(
        &progress_of(&b, &a).expect("progress"),
        Some(&partial)
    ));
}

#[test]
fn a_pull_cannot_apply_an_older_group_after_a_newer_page() {
    let b = Device::new();
    write_thread(&b, "x", "base");
    let (origin, newer) = foreign_change("chat_threads");
    let newer_time = newer
        .hlc
        .split_once('/')
        .and_then(|(time, _)| time.parse::<u64>().ok())
        .expect("timestamp");
    let node = u128::from_le_bytes(*origin.as_bytes());
    let mut older = newer.clone();
    older.hlc = format!("{}/{node:x}", newer_time - 1);

    let mut inbox = Inbox::new();
    inbox
        .receive(
            &b.replica,
            Page {
                changes: vec![newer],
                group_continues: false,
                more: true,
                served: Vector::new(),
            },
        )
        .expect("newer page");
    assert!(matches!(
        inbox.receive(&b.replica, page_with(older)),
        Err(InboundError::Malformed(
            "groups out of HLC order across pages"
        ))
    ));
}
