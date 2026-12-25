use std::sync::Arc;

use haex_crdt::rusqlite::Connection;
use serde_json::json;
use tempfile::TempDir;

use super::{Store, StoreError};
use crate::agent_host::host::store_schema::{SCHEMA_VERSION, TABLE_NAMES};
use crate::agent_host::protocol::envelope::{Envelope, MessageType, Reason};
use crate::agent_host::protocol::limits::DEFAULT_SKEW_TOLERANCE_MS;
use crate::agent_host::protocol::seal::PeerKey;
use crate::agent_host::protocol::validity::{check, Policy};

#[path = "store_events_tests.rs"]
mod events;
#[path = "store_nonces_and_pruning_tests.rs"]
mod nonces_and_pruning;
#[path = "store_results_tests.rs"]
mod results;
#[path = "store_schema_tests.rs"]
mod schema;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const SESSION: &str = "11111111-1111-4111-8111-111111111111";

impl Store {
    /// Makes every later write fail as a full disk would (`PRAGMA query_only`), or lifts that.
    pub(crate) fn refuse_writes(&self, refuse: bool) {
        // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
        #[allow(clippy::disallowed_methods)]
        let conn = self
            .conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let conn = conn.as_ref().expect("the store is open");
        conn.pragma_update(None, "query_only", refuse)
            .expect("the pragma is set");
    }
}

fn key(byte: u8) -> PeerKey {
    PeerKey([byte; 32])
}

fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("host.db"), DEFAULT_SKEW_TOLERANCE_MS).expect("open the store")
}

/// A sealed message that names its recipient and number, so a test can tell the rows apart.
fn seal_of(seq: u64, recipient: &PeerKey) -> Result<Vec<u8>, String> {
    Ok(format!("sealed {seq} for {}", recipient.0[0]).into_bytes())
}

fn append_event(store: &Store, kind: &str, now_ms: i64, recipients: &[PeerKey]) -> u64 {
    store
        .append_event(
            SESSION,
            kind,
            &json!({"n": now_ms}),
            now_ms,
            recipients,
            &mut seal_of,
        )
        .expect("append an event")
}

fn append_result(
    store: &Store,
    recipient: &PeerKey,
    command: &str,
    body: serde_json::Value,
) -> u64 {
    store
        .append_result(recipient, command, &body, 1_000, &mut |seq| {
            Ok(format!("result {seq}").into_bytes())
        })
        .expect("append a result")
}
