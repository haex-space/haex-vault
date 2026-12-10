//! Changes around the removal of an extension with "delete data" (spec 017, research R11), and
//! the development version that owns a prefix (US12).

use haex_crdt::compare_hlc_strings;

use super::*;
use crate::extensions::registry::purge::{self, Removal};

const EXT: &str = "9c1f6b1e-37a8-4d0e-8d55-5f2b2a9b7e01";

/// Marks the own extension as removed with "delete data" on `device`, at the HLC of that write.
fn purge_own(device: &Device) {
    let prefix = own();
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO extensions (id, public_key, name, installed_at, updated_at) \
                 VALUES (?1, ?2, ?3, 1, 1)",
                params![EXT, prefix.public_key.as_str(), prefix.name.as_str()],
            )?;
            tx.execute(
                "UPDATE extensions SET state = 'removed', purge_data = 1, \
                 purge_hlc = haex_hlc_no_sync WHERE id = ?1",
                params![EXT],
            )
            .map(drop)
        })
        .expect("purge");
}

/// The `purge_hlc` of the removal `purge_own` made.
fn purge_hlc(device: &Device) -> String {
    query::read(device.db(), |r| {
        r.query_row(
            "SELECT purge_hlc FROM extensions WHERE id = ?1",
            params![EXT],
            |row| row.get(0),
        )
    })
    .expect("purge_hlc")
    .expect("a removal")
}

/// Records on `device` that it cleared up for the removal of `purge_own`, as the clear-up does.
fn cleared_up(device: &Device) {
    write(
        device,
        "INSERT INTO extension_purges_applied_no_sync (extension_id, purge_hlc) \
         SELECT id, purge_hlc FROM extensions",
    );
}

#[test]
fn changes_older_than_a_purge_are_dropped_and_newer_ones_wait_for_the_clear_up() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&b, PAGES);
    write(
        &a,
        "INSERT INTO t:pages (id, body) VALUES ('old', 'before')",
    );
    purge_own(&b);

    b.pull_from(&a);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages"),
        0,
        "older than the purge"
    );
    assert!(held(&b).is_empty(), "dropped, not held");

    // Newer than the removal, before B cleared up for it: the clear-up must not drop it.
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('new', 'after')");
    b.pull_from(&a);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);
    assert_eq!(held(&b), vec![(scoped(), policy(AWAITING_PURGE))]);

    // The extension's reconcile retries what is held once the clear-up ran.
    cleared_up(&b);
    let outcome = b.db().retry_held().expect("retry");
    assert_eq!(outcome.released.len(), 1);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE id = 'new'"),
        1
    );

    write(
        &a,
        "INSERT INTO t:pages (id, body) VALUES ('later', 'after')",
    );
    b.pull_from(&a);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE id = 'later'"),
        1,
        "after the clear-up newer changes apply directly"
    );
}

#[test]
fn a_removal_earlier_in_the_same_pull_holds_the_newer_rows_of_its_extension() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&b, PAGES);
    register(&a, EXT);
    b.pull_from(&a);

    // One pull carries the removal and rows written after it (a reinstall elsewhere).
    write(
        &a,
        &format!(
            "UPDATE extensions SET state = 'removed', purge_data = 1, \
             purge_hlc = haex_hlc_no_sync WHERE id = '{EXT}'"
        ),
    );
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('new', 'after')");
    b.pull_from(&a);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);
    assert_eq!(held(&b), vec![(scoped(), policy(AWAITING_PURGE))]);
}

#[test]
fn a_keep_data_removal_after_a_cleared_delete_data_one_still_drops_older_changes() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&b, PAGES);
    write(
        &a,
        "INSERT INTO t:pages (id, body) VALUES ('old', 'before')",
    );
    purge_own(&b);
    // B cleared up for that "delete data" removal, then the extension was reinstalled and removed
    // again with "keep data": the registry row names only the later removal now.
    write(
        &b,
        "INSERT INTO extension_purges_applied_no_sync (extension_id, purge_hlc, data_purge_hlc) \
         SELECT id, purge_hlc, purge_hlc FROM extensions",
    );
    write(
        &b,
        "UPDATE extensions SET purge_data = 0, purge_hlc = haex_hlc_no_sync",
    );
    write(
        &b,
        "UPDATE extension_purges_applied_no_sync SET purge_hlc = \
         (SELECT purge_hlc FROM extensions)",
    );

    b.pull_from(&a);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages"),
        0,
        "older than the delete-data removal: still dropped"
    );
}

#[test]
fn deleting_the_data_discards_the_held_groups_up_to_the_removal() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    write(
        &a,
        "INSERT INTO t:pages (id, body) VALUES ('old', 'before')",
    );
    // B does not have the table yet: the group waits, and nothing knows of a removal.
    b.pull_from(&a);
    assert_eq!(held(&b).len(), 1);

    purge_own(&b);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('new', 'after')");
    b.pull_from(&a);
    assert_eq!(
        held(&b),
        vec![
            (scoped(), policy(AWAITING_PURGE)),
            (scoped(), policy(AWAITING_PURGE)),
        ]
    );

    // The clear-up for the removal: the group up to it never applies, the newer one belongs to a
    // reinstall and stays.
    let removal = Removal {
        extension_id: uuid::Uuid::parse_str(EXT).unwrap(),
        prefix: own(),
        purge_data: true,
        purge_hlc: purge_hlc(&b),
    };
    purge::run(&b.vault_db(), &removal, b.db().device_id()).expect("clear up");

    let waiting = held(&b);
    assert_eq!(waiting.len(), 1, "only the newer group is left");
    assert_eq!(waiting[0].0, scoped());
    let hlcs: Vec<String> = b
        .db()
        .held_groups()
        .expect("held")
        .into_iter()
        .map(|g| g.hlc)
        .collect();
    assert_eq!(
        compare_hlc_strings(&hlcs[0], &removal.purge_hlc),
        std::cmp::Ordering::Greater
    );
}

#[test]
fn rows_wait_while_a_development_version_owns_the_prefix() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&b, PAGES);
    let prefix = own();
    write(
        &b,
        &format!(
            "INSERT INTO dev_extensions_no_sync (id, public_key, name, vault_device_uuid, \
             project_path, dev_url, installed_at, updated_at) \
             VALUES ('dev', '{}', '{}', 'me', '/p', 'http://x', 1, 1)",
            prefix.public_key.as_str(),
            prefix.name.as_str()
        ),
    );
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");

    b.pull_from(&a);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);
    assert_eq!(held(&b), vec![(scoped(), policy(DEV_VERSION))]);

    // Unloaded: the retry of the next reconcile applies them.
    write(&b, "DELETE FROM dev_extensions_no_sync");
    b.db().retry_held().expect("retry");
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 1);
    assert!(held(&b).is_empty());
}
