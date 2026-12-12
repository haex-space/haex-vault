//! What a device that holds groups serves to others (#1336, SYNC-1): never progress past a group
//! it holds back, or the puller would count the group as received and nobody sends it again.
//! haex-crdt's `served_progress` caps it; a migration that lets the group apply lifts the cap.

use haex_crdt::compare_hlc_strings;

use super::*;
use crate::sync::outbound::{serve, Served};
use crate::sync::progress::{self, Vector};
use crate::sync::resync::prune_absent_and_advance;

fn pages(device: &Device) -> i64 {
    count(device, "SELECT COUNT(*) FROM t:pages")
}

/// The HLC of the group `device` holds.
fn held_hlc(device: &Device) -> String {
    let groups = device.db().held_groups().expect("held groups");
    assert_eq!(groups.len(), 1, "one held group");
    groups.into_iter().next().expect("one").hlc
}

fn title(device: &Device, id: &str) -> String {
    query::read(device.db(), |r| {
        r.query_row(
            "SELECT title FROM chat_threads WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
    })
    .expect("title")
    .expect("a row")
}

/// What `into` does with a snapshot of `from`: applies every page, then prunes what the snapshot
/// did not carry.
fn replace_from(from: &Device, into: &Device) {
    let Served::Pages(mut outbox) = serve(&from.replica, &Vector::new(), true).expect("serve")
    else {
        panic!("a snapshot request is always served");
    };
    let mut inbox = Inbox::for_snapshot();
    while let Some(page) = outbox.next_page() {
        inbox.receive(&into.replica, page).expect("receive page");
    }
    let (kept, served) = inbox.into_snapshot().expect("a finished snapshot");
    prune_absent_and_advance(&into.replica, &kept, &served).expect("prune");
}

/// `x` wrote a page, `a` lacks the extension and holds it.
fn x_wrote_and_a_held() -> (Device, Device, Device) {
    let (x, a, b) = (Device::new(), Device::new(), Device::new());
    ddl(&x, PAGES);
    ddl(&b, PAGES);
    write(&x, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    a.pull_from(&x);
    assert_eq!(held(&a).len(), 1, "a holds the group");
    (x, a, b)
}

#[test]
fn a_pull_from_a_holding_device_does_not_count_its_held_group_as_received() {
    let (x, a, b) = x_wrote_and_a_held();
    let group = held_hlc(&a);

    b.pull_from(&a);
    assert_eq!(
        pages(&b),
        0,
        "a holds the group back, it has not applied it"
    );
    let reached = b.replica.progress().expect("progress");
    assert!(
        reached
            .get(&x.db().device_id())
            .is_none_or(|cursor| compare_hlc_strings(cursor, &group).is_lt()),
        "b's progress for x stays below the held group"
    );

    b.pull_from(&x);
    assert_eq!(pages(&b), 1, "x sends the group to b, nobody skipped it");
}

#[test]
fn groups_of_an_origin_after_a_held_one_wait_with_it() {
    let (x, a, b) = x_wrote_and_a_held();
    write_thread(&x, "later");
    a.pull_from(&x);
    assert_eq!(threads(&a), 1, "a applies what does not need the extension");

    b.pull_from(&a);
    assert_eq!(
        threads(&b),
        0,
        "progress is one cursor per origin: it cannot skip the group"
    );

    b.pull_from(&x);
    assert_eq!((pages(&b), threads(&b)), (1, 1));
}

#[test]
fn a_device_serves_the_group_again_once_it_applied_it() {
    let (_x, a, b) = x_wrote_and_a_held();

    ddl(&a, PAGES);
    assert!(held(&a).is_empty());

    b.pull_from(&a);
    assert_eq!(pages(&b), 1);
}

#[test]
fn a_snapshot_of_a_holding_device_does_not_prune_the_rows_it_holds() {
    let (x, a, b) = x_wrote_and_a_held();
    b.pull_from(&x);
    assert_eq!(pages(&b), 1);

    replace_from(&a, &b);

    assert_eq!(pages(&b), 1, "a never applied the rows, it only holds them");
}

#[test]
fn a_capped_pull_does_not_serve_a_row_whose_later_cells_it_holds_back() {
    let (x, a, b) = (Device::new(), Device::new(), Device::new());
    ddl(&x, PAGES);
    write_thread(&x, "t1");
    write(&x, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    write(
        &x,
        "UPDATE chat_threads SET title = 'later' WHERE id = 't1'",
    );
    a.pull_from(&x);
    assert_eq!(held(&a).len(), 1, "a holds the group");

    b.pull_from(&a);
    assert_eq!(threads(&b), 0, "b is not given a row a holds cells of back");

    ddl(&a, PAGES);
    b.pull_from(&a);
    assert_eq!(threads(&b), 1);
    assert_eq!(title(&b, "t1"), "later");
}

#[test]
fn a_capped_snapshot_does_not_prune_a_row_its_cap_holds_back() {
    let (x, a, b) = (Device::new(), Device::new(), Device::new());
    ddl(&x, PAGES);
    write_thread(&x, "t1");
    b.pull_from(&x);
    write_thread(&x, "t2");
    b.pull_from(&x);
    write(&x, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    write(
        &x,
        "UPDATE chat_threads SET title = 'later' WHERE id = 't1'",
    );
    a.pull_from(&x);
    assert_eq!(held(&a).len(), 1, "a holds the group");

    replace_from(&a, &b);
    assert_eq!(threads(&b), 2, "the snapshot keeps what its cap holds back");

    ddl(&a, PAGES);
    b.pull_from(&a);
    assert_eq!(title(&b, "t1"), "later");
}

#[test]
fn a_peer_pulls_again_once_the_cap_is_lifted() {
    let (_x, a, b) = x_wrote_and_a_held();
    b.pull_from(&a);
    let advertised = a.replica.served().expect("served");
    assert!(
        progress::has_more(&a.replica.progress().expect("progress"), &advertised),
        "a advertises the cap, not its stored progress"
    );

    ddl(&a, PAGES);

    let lifted = a.replica.served().expect("served");
    assert_ne!(
        lifted, advertised,
        "the lifted cap changes what a advertises"
    );
    b.pull_from(&a);
    assert_eq!(pages(&b), 1);
}
