//! Parking groups for extension tables (spec 017, T075, research R10, R11).

use std::sync::Arc;

use haex_crdt::rusqlite::params;
use haex_crdt::{AuthContext, Authorization, GuardedWriteOptions, SqlGuard};

use super::*;
use crate::extensions::registry::status::{self, DeviceStatus, PARKED_LIMIT};
use crate::extensions::sql::test_support::{own, t};
use crate::storage::query::{self, Query};
use crate::sync::change::PAGE_BUDGET;
use crate::sync::inbound::tests::{foreign_change, page_with};
use crate::sync::inbound::Inbox;
use crate::sync::outbound::serve_pull_with_budget;
use crate::sync::test_support::Device;

#[path = "inbound_park_parking_tests.rs"]
mod parking;
#[path = "inbound_park_parking_limit_tests.rs"]
mod parking_limit;
#[path = "inbound_park_purges_tests.rs"]
mod purges;
#[path = "inbound_park_serve_tests.rs"]
mod serve;

/// Runs `sql` (with `t:` for the own prefix) as a migration would: guarded, in schema mode.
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

fn write(device: &Device, sql: &str) {
    let sql = t(sql);
    device
        .db()
        .write(|tx| tx.execute(&sql, &[]).map(drop))
        .expect("write");
}

fn count(device: &Device, sql: &str) -> i64 {
    let sql = t(sql);
    query::read(device.db(), |r| r.query_row(&sql, &[], |row| row.get(0)))
        .expect("count")
        .unwrap_or(0)
}

fn parked(device: &Device) -> Vec<(String, String)> {
    query::read(device.db(), |r| {
        r.query_map(
            "SELECT extension_prefix, reason FROM sync_parked_groups_no_sync ORDER BY id",
            &[],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    })
    .expect("parked")
}

fn write_thread(device: &Device, id: &str) {
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO chat_threads (id, title, created_at, updated_at) VALUES (?1, 't', 1, 1)",
                params![id],
            )
            .map(drop)
        })
        .expect("thread");
}

fn threads(device: &Device) -> i64 {
    count(device, "SELECT COUNT(*) FROM chat_threads")
}

const PAGES: &str = "CREATE TABLE t:pages (id TEXT PRIMARY KEY, body TEXT)";

/// Marks the own extension as removed with "delete data" on `device`, at the HLC of that write.
fn purge_own(device: &Device) {
    let prefix = own();
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO extensions (id, public_key, name, installed_at, updated_at) \
                 VALUES ('ext', ?1, ?2, 1, 1)",
                params![prefix.public_key.as_str(), prefix.name.as_str()],
            )?;
            tx.execute(
                "UPDATE extensions SET state = 'removed', purge_data = 1, \
                 purge_hlc = haex_hlc_no_sync WHERE id = 'ext'",
                &[],
            )
            .map(drop)
        })
        .expect("purge");
}

/// Records on `device` that it cleared up for the removal of `purge_own`, as the clear-up does.
fn cleared_up(device: &Device) {
    write(
        device,
        "INSERT INTO extension_purges_applied_no_sync (extension_id, purge_hlc) \
         SELECT id, purge_hlc FROM extensions WHERE id = 'ext'",
    );
}

fn pull_with(into: &Device, from: &Device, mut inbox: Inbox) {
    let theirs = into.replica.progress().expect("progress");
    let mut outbox = serve_pull_with_budget(&from.replica, &theirs, PAGE_BUDGET).expect("serve");
    while let Some(page) = outbox.next_page() {
        inbox.receive(&into.replica, page).expect("receive");
    }
}

/// The state of extension `id` on `device`: status and error.
fn state_of(device: &Device, id: &str) -> Option<(String, Option<String>)> {
    let row = crate::extensions::ids::device_status_id(
        uuid::Uuid::parse_str(id).unwrap(),
        device.db().device_id(),
    )
    .to_string();
    query::read(device.db(), |r| {
        r.query_row(
            "SELECT status, error FROM extension_device_status WHERE id = ?1",
            params![row],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    })
    .expect("state")
}

#[path = "inbound_park_split_tests.rs"]
mod split;

#[path = "inbound_park_edge_tests.rs"]
mod edges;

#[path = "inbound_park_schema_change_tests.rs"]
mod schema_changes;
