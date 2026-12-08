//! Files between two vaults over a Nostr-Relay and a Blossom-Server in the process (spec 072 T059,
//! US3 scenarios 1, 2, 5, 6, 8): the receiver open or closed, above the download limit, refused by
//! the server or without one, a blob that is gone, and the receiver's second device downloading
//! itself.

use crate::chat::peer::delivery::now_ms;
use crate::storage::query::Query;
use std::sync::{Arc, Barrier, Mutex};

use super::*;
use crate::chat::peer::files::test_server::BlossomTestServer;
use crate::chat::peer::messages::PeerMessage;
use crate::chat::peer::test_support::{mock_relay, two_vaults, ChatDevice};
use crate::passwords::access::Caller;
use crate::passwords::model::{ItemPatch, Patch};
use crate::remote_storage::address::SystemResolver;

#[path = "transfers_delivery_tests.rs"]
mod delivery;
#[path = "transfers_failures_tests.rs"]
mod failures;
#[path = "transfers_limits_tests.rs"]
mod limits;
#[path = "transfers_segments_and_changes_tests.rs"]
mod segments_and_changes;
#[path = "transfers_uploads_tests.rs"]
mod uploads;

const PLAN: &[u8] = b"%PDF-1.7 the plan for saturday, never in plaintext on a server";

fn picked(bytes: &[u8]) -> Picked {
    Picked::in_memory("Plan.pdf", "application/pdf", bytes.to_vec(), false)
}

async fn send_file(from: &ChatDevice, to: &ChatDevice, text: &str, bytes: &[u8]) -> Result<Uuid> {
    send_picked(from, to, text, picked(bytes)).await
}

async fn send_picked(from: &ChatDevice, to: &ChatDevice, text: &str, file: Picked) -> Result<Uuid> {
    let thread = from.thread_with(to);
    let (own, peer) = (from.me.vault_hex.clone(), to.me.vault_hex.clone());
    from.db
        .write_blocking(move |tx| {
            Ok(crate::chat::peer::store::open_direct(
                tx,
                &own,
                &peer,
                now_ms(),
            )?)
        })
        .expect("open");
    let files = from.session.files.get().expect("files").clone();
    let event = crate::chat::peer::envelope::new_event_id();
    let sent = files.send(&from.me, thread, &event, text, vec![file]).await;
    from.session.kick.notify_one();
    sent
}

fn file_state(messages: &[PeerMessage]) -> Option<String> {
    messages
        .iter()
        .flat_map(|m| &m.attachments)
        .next()
        .and_then(|a| a.state.clone())
}

fn attachment_id(messages: &[PeerMessage]) -> String {
    messages
        .iter()
        .flat_map(|m| &m.attachments)
        .next()
        .expect("an attachment")
        .id
        .clone()
}

async fn stored(device: &ChatDevice, id: &str) -> Option<Vec<u8>> {
    device
        .session
        .files
        .get()
        .expect("files")
        .store
        .get(id)
        .await
        .expect("read")
}

/// More than one part of the store (8 MiB) and more than eight segments, deterministic.
fn many_segments() -> Vec<u8> {
    (0..9 * 1024 * 1024 + 17)
        .map(|i| (i * 31 % 251) as u8)
        .collect()
}

async fn orphan_rows(files: &ChatFiles) -> i64 {
    files
        .db
        .read(|r| {
            r.query_row(
                "SELECT COUNT(*) FROM chat_blobs_no_sync WHERE attachment_id LIKE 'orphan-cleanup:%'",
                params![],
                |row| row.get::<_, i64>(0),
            )
        })
        .await
        .expect("count")
        .unwrap_or(0)
}
