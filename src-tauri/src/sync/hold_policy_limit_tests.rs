//! What happens when the held groups of an extension reach their limit (spec 017, research R10;
//! spec 118, FR-009).

use super::*;
use crate::extensions::registry::status::{self, DeviceStatus, PARKED_LIMIT};

const EXT: &str = "0b1e7c2a-63d4-4f7a-9d4e-6a0c2f5e8a11";

/// The size haex-crdt counts for the first group `a` sends of a table the receiver lacks.
fn group_bytes_of(a: &Device) -> usize {
    let probe = Device::new();
    pull_with(&probe, a, Inbox::new());
    probe.db().held_groups().expect("held")[0].bytes
}

#[test]
fn at_the_limit_progress_waits_instead_of_dropping() {
    let a = Device::new();
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p2', 'two')");
    // Room for one group only.
    let b = Device::with_hold_limit(group_bytes_of(&a));

    b.pull_from(&a);
    assert_eq!(held(&b).len(), 1);
    let stopped = b.replica.progress().expect("progress");
    // The second group was not kept: its origin's progress stays below it, so it comes again.
    let second: String = query::read(a.db(), |r| {
        r.query_row(
            &t("SELECT haex_hlc_no_sync FROM t:pages WHERE id = 'p2'"),
            &[],
            |row| row.get(0),
        )
    })
    .expect("hlc")
    .expect("row");
    let reached = stopped.get(&a.db().device_id()).expect("progress of A");
    assert_eq!(
        haex_crdt::compare_hlc_strings(reached, &second),
        std::cmp::Ordering::Less
    );
    // With the table here, the first group applies, and the second comes again and applies too.
    ddl(&b, PAGES);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 1);
    b.pull_from(&a);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 2);
    assert!(held(&b).is_empty());
    assert_ne!(stopped, b.replica.progress().expect("progress"));
}

#[test]
fn at_the_limit_the_state_here_says_so_until_the_extension_starts() {
    let (a, b) = (Device::new(), Device::with_hold_limit(0));
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    register(&b, EXT);

    // No room at all: the group is not kept, and the state here tells why.
    b.pull_from(&a);
    assert!(held(&b).is_empty());
    assert_eq!(
        state_of(&b, EXT),
        Some(("transferring".to_owned(), Some(PARKED_LIMIT.to_owned())))
    );

    let ext = uuid::Uuid::parse_str(EXT).unwrap();
    let me = b.db().device_id();
    let set = |state: DeviceStatus| {
        b.db()
            .write(|tx| status::set(tx, ext, me, state, None, None, 2).map_err(Into::into))
            .expect("set")
    };
    set(DeviceStatus::Transferring);
    assert_eq!(
        state_of(&b, EXT).and_then(|(_, error)| error).as_deref(),
        Some(PARKED_LIMIT),
        "still transferring: the reason stays"
    );
    set(DeviceStatus::Ready);
    assert_eq!(state_of(&b, EXT), Some(("ready".to_owned(), None)));
}

#[test]
fn a_registry_arriving_after_the_limit_page_still_gets_the_limit_error() {
    let (a, b) = (Device::new(), Device::with_hold_limit(0));
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    // The first group's size gives a budget that keeps the later registry write on a page of its
    // own.
    let first = group_bytes_of(&a);
    pull_with(&b, &a, Inbox::new());
    assert!(state_of(&b, EXT).is_none());

    register(&a, EXT);

    let theirs = b.replica.pull_vector().expect("vector");
    let mut outbox =
        crate::sync::outbound::serve_pull_with_budget(&a.replica, &theirs, first + first / 2)
            .expect("serve");
    let mut inbox = Inbox::new();
    let first_page = outbox.next_page().expect("data page");
    assert!(first_page.more, "the registry must be on a later page");
    inbox.receive(&b.replica, first_page).expect("data page");
    assert!(state_of(&b, EXT).is_none());
    while let Some(page) = outbox.next_page() {
        inbox.receive(&b.replica, page).expect("registry page");
    }

    assert_eq!(
        state_of(&b, EXT),
        Some(("transferring".to_owned(), Some(PARKED_LIMIT.to_owned())))
    );
}

#[test]
fn a_snapshot_counts_held_rows_as_carried() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    let theirs = b.replica.progress().expect("progress");
    let mut outbox = crate::sync::outbound::serve_pull_with_budget(
        &a.replica,
        &theirs,
        crate::sync::change::PAGE_BUDGET,
    )
    .expect("serve");
    let mut inbox = Inbox::for_snapshot();
    while let Some(page) = outbox.next_page() {
        inbox.receive(&b.replica, page).expect("receive");
    }
    let (rows, _) = inbox.into_snapshot().expect("snapshot");
    assert!(rows.iter().any(|(table, _)| *table == t("t:pages")));
    assert_eq!(held(&b).len(), 1);
}
