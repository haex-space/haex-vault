//! The outbox's back-off, failures without an end, sending again and "Erneut senden" (spec 072
//! T026, research R6; spec 095 T028, T031, T033).

//! spaex: These integration tests currently share one vault fixture and exercise transitions of
//! the same persisted outbox state. Split the resend schedule and resend lifecycle cases into
//! `outbox_resend_tests.rs` when the next resend behavior is added; keep failure/back-off cases here.

use super::*;
use crate::chat::peer::ids;
use crate::chat::peer::ratchet::RESEND_AFTER_MS;
use crate::chat::peer::receive::{ensure_delivery, insert_message, MessageRow};
use crate::chat::peer::test_support::{two_vaults, ChatDevice};
use crate::storage::query::Query;
use crate::vault_gate::VaultDb;

#[path = "outbox_acceptance_tests.rs"]
mod acceptance;
#[path = "outbox_backoff_and_failure_tests.rs"]
mod backoff_and_failure;
#[path = "outbox_parking_tests.rs"]
mod parking;
#[path = "outbox_resends_tests.rs"]
mod resends;

const PEER: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";
const OTHER: &str = "c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3";
const MESSAGE: &str = "0b5c3f0e-4f6c-5c55-9a55-4b0d6f8a1e01";

fn queued(db: &VaultDb, now: i64) -> Entry {
    db.write_blocking(move |tx| {
        ensure_delivery(tx, MESSAGE.parse().expect("uuid"), PEER)?;
        enqueue(
            tx,
            "e1",
            "t1",
            Some(MESSAGE),
            &Rumor {
                kind: 24120,
                content: "{}".into(),
            },
            &[PEER.to_owned()],
            &[PEER.to_owned()],
            now,
        )?;
        Ok(())
    })
    .expect("enqueue");
    due(db, now).into_iter().next().expect("due at once")
}

fn due(db: &VaultDb, now: i64) -> Vec<Entry> {
    db.read_blocking(move |r| Ok(super::due(r, now)?))
        .expect("due")
}

fn attempt(db: &VaultDb, entry: &Entry, attempt: Attempt, now: i64) {
    let entry = entry.clone();
    db.write_blocking(move |tx| Ok(record(tx, &entry, &attempt, now)?))
        .expect("record");
}

fn delivery(db: &VaultDb) -> (Option<i64>, Option<i64>, Option<String>) {
    let id = ids::delivery_id(MESSAGE.parse().expect("uuid"), PEER).to_string();
    db.read_blocking(move |r| {
        Ok(r.query_row(
            "SELECT sent_at, failed_at, failed_reason FROM chat_deliveries WHERE id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?
        .expect("row"))
    })
    .expect("read")
}

fn not_yet() -> Attempt {
    Attempt {
        error: Some("offline".into()),
        ..Attempt::default()
    }
}

/// An attempt that made wraps for the peer's devices, none of which a Nostr-Relay took.
fn unaccepted() -> Attempt {
    Attempt {
        unaccepted: vec![PEER.to_owned()],
        ..not_yet()
    }
}

fn next_at(db: &VaultDb) -> i64 {
    db.read_blocking(|r| {
        Ok(r.query_row(
            "SELECT next_at FROM chat_outbox_no_sync WHERE id = 'e1'",
            &[],
            |row| row.get::<_, i64>(0),
        )?
        .expect("row"))
    })
    .expect("read")
}
