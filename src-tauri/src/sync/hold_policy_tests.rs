//! Extension data that cannot apply yet waits, kept by haex-crdt (spec 118, US2, SC-004).
//!
//! The outcomes of the park system of spec 017, now reached with the crate's holds and the
//! policy of [`super`]: two stores on the two-store harness, one pulling from the other.

use std::sync::Arc;

use haex_crdt::rusqlite::params;
use haex_crdt::{AuthContext, Authorization, GuardedWriteOptions, HeldReason, SqlGuard};

use super::*;
use crate::extensions::sql::test_support::{own, t};
use crate::storage::query::{self, Query};
use crate::sync::inbound::tests::{foreign_change, page_with};
use crate::sync::inbound::{InboundError, Inbox};
use crate::sync::test_support::Device;

#[path = "hold_policy_limit_tests.rs"]
mod limit;
#[path = "hold_policy_missing_tests.rs"]
mod missing;
#[path = "hold_policy_outdated_tests.rs"]
mod outdated;
#[path = "hold_policy_removal_tests.rs"]
mod removal;
#[path = "hold_policy_scope_tests.rs"]
mod scope;
#[path = "hold_policy_serve_tests.rs"]
mod serve;
#[path = "hold_policy_unknown_signer_tests.rs"]
mod unknown_signer;

const PAGES: &str = "CREATE TABLE t:pages (id TEXT PRIMARY KEY NOT NULL, body TEXT)";

/// Runs `sql` (with `t:` for the own prefix) as a migration would: guarded, in schema mode, so
/// haex-crdt retries what it holds afterwards.
fn ddl(device: &Device, sql: &str) {
    ddl_all(device, &[sql]);
}

/// Several statements of one migration, in one write.
fn ddl_all(device: &Device, statements: &[&str]) {
    let guard = SqlGuard {
        authorizer: Arc::new(|_: &AuthContext<'_>| Authorization::Allow),
        progress: None,
        max_value_bytes: None,
    };
    let statements: Vec<String> = statements.iter().map(|sql| t(sql)).collect();
    device
        .db()
        .write_guarded_with(
            &guard,
            GuardedWriteOptions {
                schema_mode: true,
                local: false,
            },
            |tx| {
                for sql in &statements {
                    tx.execute(sql, &[])?;
                }
                Ok(())
            },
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

/// What haex-crdt holds on `device`, in HLC order: the scope and why.
fn held(device: &Device) -> Vec<(Option<String>, HeldReason)> {
    let mut groups = device.db().held_groups().expect("held groups");
    groups.sort_by(|a, b| haex_crdt::compare_hlc_strings(&a.hlc, &b.hlc));
    groups.into_iter().map(|g| (g.scope, g.reason)).collect()
}

/// Whether the held groups of `device` are marked for a fresh copy, in HLC order.
fn refetching(device: &Device) -> Vec<bool> {
    let mut groups = device.db().held_groups().expect("held groups");
    groups.sort_by(|a, b| haex_crdt::compare_hlc_strings(&a.hlc, &b.hlc));
    groups.into_iter().map(|g| g.refetch).collect()
}

/// The own extension as the scope of a held group.
fn scoped() -> Option<String> {
    Some(own().to_string())
}

fn policy(reason: &str) -> HeldReason {
    HeldReason::Policy(reason.to_owned())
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

/// A pull of `from` into `into` through `inbox`, as one pull.
fn pull_with(into: &Device, from: &Device, mut inbox: Inbox) {
    let theirs = into.replica.pull_vector().expect("vector");
    let mut outbox = crate::sync::outbound::serve_pull_with_budget(
        &from.replica,
        &theirs,
        crate::sync::change::PAGE_BUDGET,
    )
    .expect("serve");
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

/// Registers the own extension on `device` as `id`.
fn register(device: &Device, id: &str) {
    let prefix = own();
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO extensions (id, public_key, name, installed_at, updated_at) \
                 VALUES (?1, ?2, ?3, 1, 1)",
                params![id, prefix.public_key.as_str(), prefix.name.as_str()],
            )
            .map(drop)
        })
        .expect("registered");
}
