//! What happens when the parking limit is reached.

use super::*;

#[test]
fn at_the_parking_limit_progress_waits_instead_of_dropping() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p2', 'two')");
    let first = {
        let probe = Device::new();
        pull_with(&probe, &a, Inbox::new());
        query::read(probe.db(), |r| {
            r.query_row(
                "SELECT bytes FROM sync_parked_groups_no_sync ORDER BY id LIMIT 1",
                &[],
                |row| row.get::<_, i64>(0),
            )
        })
        .expect("bytes")
        .expect("one parked")
    };

    // Room for one group only.
    pull_with(
        &b,
        &a,
        Inbox::with_park_limit(usize::try_from(first).unwrap()),
    );
    assert_eq!(parked(&b).len(), 1);
    let stopped = b.replica.progress().expect("progress");

    // The second group comes again; with room it is parked, the first not twice.
    pull_with(&b, &a, Inbox::new());
    assert_eq!(parked(&b).len(), 2);
    assert_ne!(stopped, b.replica.progress().expect("progress"));

    ddl(&b, PAGES);
    replay_ready(b.db(), &|| false).expect("replay");
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 2);
}

#[test]
fn at_the_parking_limit_the_state_here_says_so_until_the_extension_starts() {
    const EXT: &str = "0b1e7c2a-63d4-4f7a-9d4e-6a0c2f5e8a11";
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    let prefix = own();
    b.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO extensions (id, public_key, name, installed_at, updated_at) \
                 VALUES (?1, ?2, ?3, 1, 1)",
                params![EXT, prefix.public_key.as_str(), prefix.name.as_str()],
            )
            .map(drop)
        })
        .expect("registered");

    // No room at all: the group is not parked, and the state here tells why.
    pull_with(&b, &a, Inbox::with_park_limit(0));
    assert!(parked(&b).is_empty());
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
    const EXT: &str = "0b1e7c2a-63d4-4f7a-9d4e-6a0c2f5e8a11";
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");

    // Fill the receiver before it knows the extension. The first group's stored size gives a
    // budget that keeps the later registry write on a separate page.
    let first = {
        let probe = Device::new();
        pull_with(&probe, &a, Inbox::new());
        query::read(probe.db(), |r| {
            r.query_row(
                "SELECT bytes FROM sync_parked_groups_no_sync ORDER BY id LIMIT 1",
                &[],
                |row| row.get::<_, i64>(0),
            )
        })
        .expect("bytes")
        .expect("one parked")
    };
    pull_with(&b, &a, Inbox::with_park_limit(0));
    assert!(state_of(&b, EXT).is_none());

    let prefix = own();
    a.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO extensions (id, public_key, name, installed_at, updated_at) \
                 VALUES (?1, ?2, ?3, 1, 1)",
                params![EXT, prefix.public_key.as_str(), prefix.name.as_str()],
            )
            .map(drop)
        })
        .expect("registered");

    let theirs = b.replica.progress().expect("progress");
    let mut outbox = serve_pull_with_budget(
        &a.replica,
        &theirs,
        usize::try_from(first).unwrap() + usize::try_from(first).unwrap() / 2,
    )
    .expect("serve");
    let mut inbox = Inbox::with_park_limit(0);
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
fn a_snapshot_counts_parked_rows_as_carried() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    let theirs = b.replica.progress().expect("progress");
    let mut outbox = serve_pull_with_budget(&a.replica, &theirs, PAGE_BUDGET).expect("serve");
    let mut inbox = Inbox::for_snapshot();
    while let Some(page) = outbox.next_page() {
        inbox.receive(&b.replica, page).expect("receive");
    }
    let (rows, _) = inbox.into_snapshot().expect("snapshot");
    assert!(rows.iter().any(|(table, _)| *table == t("t:pages")));
}
