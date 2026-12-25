//! Tests of the digest of what the sync would send (spec 111 T041, SC-009, research A2).

use std::sync::Arc;

use haex_crdt::rusqlite::params;
use haex_crdt::{AuthContext, Authorization, GuardedWriteOptions, SqlGuard};

use super::store::{self, NewRun};
use super::sync_digest::{sync_digest, SyncDigest};
use crate::extensions::sql::test_support::t;
use crate::sync::outbound::{serve_pull, Outbox};
use crate::sync::progress::Vector;
use crate::sync::test_support::Device;

const PAGES: &str = "CREATE TABLE t:pages (id TEXT PRIMARY KEY NOT NULL, body TEXT)";

fn digest(device: &Device) -> SyncDigest {
    sync_digest(device.db()).expect("digest")
}

fn write(device: &Device, sql: &str) {
    let sql = t(sql);
    device
        .db()
        .write(|tx| tx.execute(&sql, &[]).map(drop))
        .expect("write");
}

fn thread(device: &Device, id: &str, title: &str) {
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO chat_threads (id, title, created_at, updated_at) VALUES (?1, ?2, 1, 1)",
                params![id, title],
            )
            .map(drop)
        })
        .expect("thread");
}

/// Runs `sql` as a migration would: guarded, in schema mode.
fn ddl(device: &Device, sql: &str) {
    let guard = SqlGuard {
        authorizer: Arc::new(|_: &AuthContext<'_>| Authorization::Allow),
        progress: None,
        max_value_bytes: None,
    };
    let sql = t(sql);
    device
        .db()
        .write_guarded_with(
            &guard,
            GuardedWriteOptions {
                schema_mode: true,
                local: false,
            },
            |tx| tx.execute(&sql, &[]).map(drop),
        )
        .expect("ddl");
}

/// How many cells a pull from `device` serves now.
fn served_cells(device: &Device) -> usize {
    let mut outbox: Outbox = serve_pull(&device.replica, &Vector::new()).expect("pull");
    let mut cells = 0;
    while let Some(page) = outbox.next_page() {
        cells += page.changes.len();
    }
    cells
}

#[test]
fn the_digest_stays_while_nothing_is_written() {
    let device = Device::new();
    thread(&device, "t1", "one");

    assert_eq!(digest(&device).written_since(&digest(&device)), 0);
}

#[test]
fn a_new_row_in_a_table_that_syncs_changes_the_digest() {
    let device = Device::new();
    let before = digest(&device);

    thread(&device, "t1", "one");

    let after = digest(&device);
    assert!(after.written_since(&before) > 0);
    assert_eq!(
        Vec::from_iter(after.tables_written_since(&before)),
        ["chat_threads"]
    );
}

#[test]
fn a_changed_cell_changes_the_digest() {
    let device = Device::new();
    thread(&device, "t1", "one");
    let before = digest(&device);

    write(
        &device,
        "UPDATE chat_threads SET title = 'two' WHERE id = 't1'",
    );

    assert!(digest(&device).written_since(&before) > 0);
}

#[test]
fn a_deleted_row_changes_the_digest() {
    let device = Device::new();
    thread(&device, "t1", "one");
    let before = digest(&device);

    write(&device, "DELETE FROM chat_threads WHERE id = 't1'");

    assert!(digest(&device).written_since(&before) > 0);
}

#[tokio::test]
async fn rows_of_the_self_test_tables_are_outside_the_digest() {
    let _turn = super::test_support::turn_async().await;
    let device = Device::new();
    thread(&device, "t1", "one");
    let before = digest(&device);

    let run = NewRun {
        run_id: "r1".to_owned(),
        started_at_ms: 1,
        vault_kind: "custom".to_owned(),
    };
    device
        .vault_db()
        .write(move |tx| store::insert_run(tx, &run))
        .await
        .expect("a run row");

    assert_eq!(digest(&device).written_since(&before), 0);
}

#[test]
fn a_write_into_a_row_the_transport_cap_holds_back_changes_the_digest() {
    // `a` holds a group of `x` it cannot apply yet. The cap this puts on what `a` serves keeps the
    // row `t1` out of a pull, so a pull of `a` cannot show a write into that row.
    let (x, a) = (Device::new(), Device::new());
    ddl(&x, PAGES);
    thread(&x, "t1", "one");
    write(&x, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    write(
        &x,
        "UPDATE chat_threads SET title = 'later' WHERE id = 't1'",
    );
    a.pull_from(&x);
    assert_eq!(
        a.db().held_groups().expect("held groups").len(),
        1,
        "a holds the group"
    );
    let (digest_before, served_before) = (digest(&a), served_cells(&a));

    // Another column than the one `x` wrote above the cap: the row stays capped as a whole.
    write(
        &a,
        "UPDATE chat_threads SET updated_at = 99 WHERE id = 't1'",
    );

    assert_eq!(
        served_cells(&a),
        served_before,
        "the cap hides the write from a pull"
    );
    assert!(
        digest(&a).written_since(&digest_before) > 0,
        "the digest sees it"
    );
}

#[test]
fn what_an_inbound_apply_brings_or_replaces_is_no_write_of_the_run() {
    let (x, a) = (Device::new(), Device::new());
    thread(&a, "t1", "mine");
    x.pull_from(&a);
    thread(&x, "t2", "theirs");
    let before = digest(&a);

    // A row of another device arrives, and `x` replaces the title `a` wrote with a newer one.
    write(
        &x,
        "UPDATE chat_threads SET title = 'newer' WHERE id = 't1'",
    );
    a.pull_from(&x);

    let after = digest(&a);
    assert_ne!(after, before, "a cell of this device was replaced");
    assert_eq!(
        after.written_since(&before),
        0,
        "neither a new row of another device nor the replaced cell is a local write"
    );
}

#[test]
fn a_local_write_after_an_inbound_apply_is_still_a_write_of_the_run() {
    let (x, a) = (Device::new(), Device::new());
    thread(&x, "t2", "theirs");
    let before = digest(&a);
    a.pull_from(&x);

    thread(&a, "t1", "mine");

    assert!(digest(&a).written_since(&before) > 0);
}

#[test]
fn a_new_own_card_is_no_write_of_the_run() {
    let device = Device::new();
    write(&device, "DELETE FROM haex_contacts_own_card");
    let before = digest(&device);

    write(
        &device,
        "INSERT INTO haex_contacts_own_card (id, card, issued_at) VALUES (1, x'01', 1)",
    );

    let after = digest(&device);
    assert_eq!(after.tables_written_since(&before).len(), 0);
}
