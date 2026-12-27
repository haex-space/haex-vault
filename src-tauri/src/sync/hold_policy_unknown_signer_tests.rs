//! Cells of a signer no device list names yet, delivered for a group that is held already: they
//! are left out and requested again, and the group stays held.

use haex_crdt::SignatureProvider;

use super::*;
use crate::sync::change::{Page, PAGE_BUDGET};
use crate::sync::outbound::serve_pull_with_budget;
use crate::sync::progress::Vector;

/// Everything `a` has, as the one page of a pull from nothing.
fn whole(a: &Device) -> Page {
    let mut outbox =
        serve_pull_with_budget(&a.replica, &Vector::new(), PAGE_BUDGET).expect("serve");
    let page = outbox.next_page().expect("a page");
    assert!(outbox.next_page().is_none(), "one page");
    page
}

/// The change group of `a` that writes a page and a thread, held on the returned device for its
/// missing table with the cells of the page only.
fn held_without_the_thread() -> (Device, Device) {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    let page = t("INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    a.db()
        .write(|tx| {
            tx.execute(&page, &[])?;
            tx.execute(
                "INSERT INTO chat_threads (id, title, created_at, updated_at) \
                 VALUES ('thread', 't', 1, 1)",
                &[],
            )
            .map(drop)
        })
        .expect("write");
    let mut first = whole(&a);
    let table = t("t:pages");
    first.changes.retain(|change| change.table == table);
    Inbox::new().receive(&b.replica, first).expect("receive");
    assert_eq!(held(&b).len(), 1);
    (a, b)
}

/// All of `a`, the cells of the thread signed by a device of no list.
fn thread_of_a_stranger(a: &Device) -> Page {
    let stranger = haex_crdt::TestSigner::new(&uuid::Uuid::new_v4().to_string());
    let mut page = whole(a);
    for change in &mut page.changes {
        if change.table == "chat_threads" {
            let column = change.to_column().expect("a column");
            let preimage = haex_crdt::column_sig_preimage(&column);
            change.sig = crate::sync::keys::hex(&stranger.sign_column(&preimage).expect("sign"));
        }
    }
    page
}

#[test]
fn a_held_group_with_cells_left_out_counts_as_held_and_comes_again() {
    let (a, b) = held_without_the_thread();
    let untouched = Inbox::new()
        .receive(&Device::new().replica, whole(&a))
        .expect("receive");

    let received = Inbox::new()
        .receive(&b.replica, thread_of_a_stranger(&a))
        .expect("receive");

    assert_eq!(received.held_groups, 1);
    assert_eq!(received.stored_bytes, untouched.stored_bytes);
    assert_eq!(threads(&b), 0, "the cells of the stranger are not applied");
    assert_eq!(
        held(&b),
        vec![(scoped(), HeldReason::MissingTable(t("t:pages")))]
    );

    // The next pull asks for the group again, and the genuine cells complete it.
    b.pull_from(&a);
    ddl(&b, PAGES);
    assert_eq!(threads(&b), 1);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 1);
    assert!(held(&b).is_empty());
}

#[test]
fn a_snapshot_does_not_cover_an_origin_with_cells_left_out() {
    let (a, b) = held_without_the_thread();
    let origin = a.db().device_id();

    let mut inbox = Inbox::for_snapshot();
    inbox
        .receive(&b.replica, thread_of_a_stranger(&a))
        .expect("receive");
    let (_, served) = inbox.into_snapshot().expect("a finished snapshot");
    assert!(!served.contains_key(&origin));
}
