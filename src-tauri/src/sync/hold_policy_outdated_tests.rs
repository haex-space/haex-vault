//! A column or table that a later migration drops or renames (spec 017, FR-037, research R10): a
//! device still on the older version writes it before it updates. The group is held for a fresh
//! copy and comes again once that device updated, shaped by its own migration.

use super::*;
use crate::extensions::registry::status::DeviceStatus;

const EXT: &str = "5d0c9e8e-3a51-4c43-9a8f-1f0f6f0a2b77";

/// Registers the own extension on `device` and marks it `status` there, as starting it does.
fn mark(device: &Device, status: DeviceStatus) {
    let prefix = own();
    let row = crate::extensions::ids::device_status_id(
        uuid::Uuid::parse_str(EXT).unwrap(),
        device.db().device_id(),
    )
    .to_string();
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO extensions (id, public_key, name, installed_at, updated_at) \
                 VALUES (?1, ?2, ?3, 1, 1)",
                params![EXT, prefix.public_key.as_str(), prefix.name.as_str()],
            )?;
            tx.execute(
                "INSERT INTO extension_device_status \
                 (id, extension_id, vault_device_uuid, status, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, 1)",
                params![
                    row,
                    EXT,
                    device.db().device_id().to_string(),
                    status.as_str()
                ],
            )
            .map(drop)
        })
        .expect("status");
}

/// Sets the state of the own extension on `device`, registered by [`mark`].
fn set_status(device: &Device, status: DeviceStatus) {
    device
        .db()
        .write(|tx| {
            tx.execute(
                "UPDATE extension_device_status SET status = ?1",
                params![status.as_str()],
            )
            .map(drop)
        })
        .expect("status");
}

/// A and B on the version with `tag`; B updates with `migration` and pulls a write of `tag` from
/// A, which still has the older version, and some core data A wrote after it. Returns both.
fn old_write_pulled(migration: &str) -> (Device, Device) {
    let (a, b) = (Device::new(), Device::new());
    for device in [&a, &b] {
        ddl(device, PAGES);
        ddl(device, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    }
    mark(&b, DeviceStatus::Ready);
    ddl(&b, migration);
    write(
        &a,
        "INSERT INTO t:pages (id, body, tag) VALUES ('p1', 'one', 'red')",
    );
    write_thread(&a, "core");

    b.pull_from(&a);
    assert_eq!(
        held(&b),
        vec![(scoped(), HeldReason::Refetch)],
        "a column that is gone: the group waits for a fresh copy"
    );
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);
    assert_eq!(threads(&b), 1, "other data of that device still arrives");

    // Until A updated, it comes again and waits again.
    b.pull_from(&a);
    assert_eq!(held(&b), vec![(scoped(), HeldReason::Refetch)]);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);

    ddl(&a, migration);
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p2', 'two')");
    b.pull_from(&a);
    assert_eq!(held(&b), vec![]);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 2);
    (a, b)
}

#[test]
fn a_write_to_a_dropped_column_waits_until_its_device_updated() {
    old_write_pulled("ALTER TABLE t:pages DROP COLUMN tag");
}

#[test]
fn a_write_to_a_renamed_column_arrives_renamed_once_its_device_updated() {
    let (a, b) = old_write_pulled("ALTER TABLE t:pages RENAME COLUMN tag TO label");
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE body = 'one'"),
        1,
        "the row of the old group arrives; the crate does not re-stamp a renamed cell"
    );
    // A writes the renamed column anew: that value travels under its new name.
    write(&a, "UPDATE t:pages SET label = 'rot' WHERE id = 'p1'");
    b.pull_from(&a);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE label = 'rot'"),
        1
    );
}

#[test]
fn a_dropped_table_waits_on_a_device_where_the_extension_is_disabled() {
    let (a, b) = (Device::new(), Device::new());
    const NOTES: &str = "CREATE TABLE t:notes (id TEXT PRIMARY KEY NOT NULL, body TEXT)";
    for device in [&a, &b] {
        ddl(device, PAGES);
        ddl(device, NOTES);
    }
    mark(&b, DeviceStatus::Disabled);
    ddl(&b, "DROP TABLE t:notes");
    write(&a, "INSERT INTO t:notes (id, body) VALUES ('n1', 'one')");

    b.pull_from(&a);
    assert_eq!(held(&b), vec![(scoped(), HeldReason::Refetch)]);

    // A dropped the table too: there is nothing to bring again, and the group, passed by its
    // origin without a fresh copy, is gone. The groups behind it apply.
    ddl(&a, "DROP TABLE t:notes");
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    b.pull_from(&a);
    assert_eq!(held(&b), vec![]);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 1);
}

#[test]
fn a_column_of_a_newer_version_waits_until_this_device_has_it() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&b, PAGES);
    mark(&b, DeviceStatus::Ready);
    // A updated; B still starts its older version, the newer bundle has not reached it.
    ddl(&a, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    write(
        &a,
        "INSERT INTO t:pages (id, body, tag) VALUES ('p1', 'one', 'red')",
    );

    b.pull_from(&a);
    assert_eq!(held(&b).len(), 1);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);

    ddl(&b, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE tag = 'red'"),
        1
    );
    assert!(held(&b).is_empty());
}

#[test]
fn a_device_not_ready_for_the_extension_holds_for_its_missing_column() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&b, PAGES);
    mark(&b, DeviceStatus::Transferring);
    ddl(&a, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    write(
        &a,
        "INSERT INTO t:pages (id, body, tag) VALUES ('p1', 'one', 'red')",
    );

    b.pull_from(&a);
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
}

#[test]
fn a_column_whose_migration_arrives_in_the_same_pull_is_held_for_it() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&b, PAGES);
    mark(&b, DeviceStatus::Ready);
    // A installs a newer version with a migration that adds the column, then writes it.
    mark(&a, DeviceStatus::Ready);
    write(
        &a,
        &format!(
            "INSERT INTO extension_migrations (id, extension_id, name, position, sql, sql_sha256) \
             VALUES ('m1', '{EXT}', '0001_tag', 1, 'ALTER TABLE x ADD COLUMN tag TEXT', 'x')"
        ),
    );
    ddl(&a, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    write(
        &a,
        "INSERT INTO t:pages (id, body, tag) VALUES ('p1', 'one', 'red')",
    );

    b.pull_from(&a);
    assert_eq!(
        held(&b),
        vec![(
            scoped(),
            HeldReason::MissingColumn {
                table: t("t:pages"),
                column: "tag".to_owned()
            }
        )],
        "this device is behind: the group applies after its migration"
    );
}

const RENAME: &str = "ALTER TABLE t:pages RENAME COLUMN tag TO label";

/// A writes `tag` (its version adds it); B, still without it, holds that group. B then updates
/// past a later version that renames `tag` and retries: the group can never apply here and is
/// marked for a fresh copy. Returns both.
fn held_then_overtaken() -> (Device, Device) {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(&b, PAGES);
    mark(&b, DeviceStatus::Transferring);
    ddl(&a, "ALTER TABLE t:pages ADD COLUMN tag TEXT");
    write(
        &a,
        "INSERT INTO t:pages (id, body, tag) VALUES ('p1', 'one', 'red')",
    );
    b.pull_from(&a);
    assert_eq!(held(&b).len(), 1);
    assert_eq!(refetching(&b), vec![false]);

    // Both steps are one migration of the newer version, so the retry only sees the result.
    ddl_all(&b, &["ALTER TABLE t:pages ADD COLUMN tag TEXT", RENAME]);
    set_status(&b, DeviceStatus::Ready);
    b.db().retry_held().expect("retry");
    assert_eq!(held(&b), vec![(scoped(), HeldReason::Refetch)]);
    assert_eq!(refetching(&b), vec![true]);
    (a, b)
}

#[test]
fn a_group_held_before_a_rename_arrives_renamed_once_fetched_again() {
    let (a, b) = held_then_overtaken();
    ddl(&a, RENAME);
    b.pull_from(&a);
    assert_eq!(held(&b), vec![], "the mark is gone");
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE body = 'one'"),
        1,
        "the fresh copy carries what A has under the new version"
    );
    write(&a, "UPDATE t:pages SET label = 'rot' WHERE id = 'p1'");
    b.pull_from(&a);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE label = 'rot'"),
        1
    );
}

#[test]
fn a_group_fetched_again_waits_while_its_device_has_the_older_version() {
    let (a, b) = held_then_overtaken();
    b.pull_from(&a);
    assert_eq!(
        held(&b),
        vec![(scoped(), HeldReason::Refetch)],
        "the mark stays until that device updated"
    );
    assert_eq!(refetching(&b), vec![true]);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM t:pages"), 0);

    ddl(&a, RENAME);
    b.pull_from(&a);
    assert_eq!(held(&b), vec![]);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE body = 'one'"),
        1
    );
}

#[test]
fn the_mark_of_a_group_overwritten_meanwhile_goes() {
    let (a, b) = held_then_overtaken();
    ddl(&a, RENAME);
    write(
        &a,
        "UPDATE t:pages SET body = 'uno', label = 'rot' WHERE id = 'p1'",
    );
    b.pull_from(&a);
    assert_eq!(held(&b), vec![]);
    assert_eq!(
        count(
            &b,
            "SELECT COUNT(*) FROM t:pages WHERE body = 'uno' AND label = 'rot'"
        ),
        1
    );
}

#[test]
fn a_pull_from_a_device_not_past_the_group_keeps_the_mark() {
    let (a, b) = held_then_overtaken();
    ddl(&a, RENAME);
    // C has nothing of A: it cannot bring the group again.
    let c = Device::new();
    b.pull_from(&c);
    assert_eq!(held(&b), vec![(scoped(), HeldReason::Refetch)]);
    b.pull_from(&a);
    assert_eq!(held(&b), vec![]);
}

/// What a device wrote before a rename reaches the others under the new name, without being
/// written again. haex-crdt 0.6.2 keeps the cell's HLC and signature under the old column name, so
/// the value stays behind; its crate spec 007 moves them to the new name.
const RENAMED_VALUE_STAYS: &str =
    "haex-crdt 0.6.2 does not carry a renamed column's earlier values (crate spec 007)";

#[test]
#[ignore = "haex-crdt 0.6.2 does not carry a renamed column's earlier values (crate spec 007)"]
fn a_value_written_before_a_rename_arrives_under_the_new_name() {
    let (_, b) = old_write_pulled(RENAME);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE label = 'red'"),
        1,
        "{RENAMED_VALUE_STAYS}"
    );
}

#[test]
#[ignore = "haex-crdt 0.6.2 does not carry a renamed column's earlier values (crate spec 007)"]
fn a_value_held_before_a_rename_arrives_under_the_new_name_once_fetched_again() {
    let (a, b) = held_then_overtaken();
    ddl(&a, RENAME);
    b.pull_from(&a);
    assert_eq!(
        count(&b, "SELECT COUNT(*) FROM t:pages WHERE label = 'red'"),
        1,
        "{RENAMED_VALUE_STAYS}"
    );
}
