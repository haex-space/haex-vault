//! Requests of strangers (spec 099 US1–US3, quickstart Q1–Q4): Ben has Anna's card, Anna has not
//! Ben's. Ben's messages, also one with a file, leave one request in Anna's "Anfragen" with the name
//! of the card they carried, one notification and nothing else, and Ben gets no receipt. Accepting
//! (reading the card in) sends Ben the answer "accepted", and his waiting messages arrive.
//! Declining blocks Ben with his card and sends him "blocked": his messages fail with that reason, a
//! new one waits, and nothing reaches Anna. A deleted contact's next message is a request again.
//! With requests of strangers off, nothing of a stranger stays, and switching them off removes the
//! open ones on every own device.

use std::sync::Arc;
use std::time::Duration;

use haex_crdt::rusqlite::params;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::chat::peer::delivery::now_ms;
use crate::chat::peer::envelope;
use crate::chat::peer::files::test_server::BlossomTestServer;
use crate::chat::peer::files::transfers::Picked;
use crate::chat::peer::messages::{self, DeliveryState};
use crate::chat::peer::receive::{insert_message, MessageRow};
use crate::chat::peer::requests::{self, Answer};
use crate::chat::peer::settings;
use crate::chat::peer::store::{self, Conversation, ConversationState, ListFilter};
use crate::chat::peer::test_support::{mock_relay, ChatDevice};
use crate::contacts::card::{format, received};
use crate::storage::query::Query;

#[path = "requests_arrival_tests.rs"]
mod arrival;
#[path = "requests_consent_tests.rs"]
mod consent_questions;
#[path = "requests_decisions_tests.rs"]
mod decisions;
#[path = "requests_switch_tests.rs"]
mod switch;

/// How long a test waits for something the other vault does.
const PATIENCE: Duration = Duration::from_secs(30);

/// Ben knows Anna, Anna does not know Ben; both vaults are open.
async fn stranger_writes() -> (ChatDevice, ChatDevice, nostr_sdk::local_relay::LocalRelay) {
    let (relay, url) = mock_relay().await;
    let anna = ChatDevice::genesis(std::slice::from_ref(&url));
    let ben = ChatDevice::genesis(&[url]);
    ben.learn(&anna).await;
    anna.start().await;
    ben.start().await;
    (anna, ben, relay)
}

fn list(device: &ChatDevice, requests: bool) -> Vec<Conversation> {
    let own = device.me.vault_hex.clone();
    device
        .db
        .read_blocking(move |r| {
            Ok(store::list(
                r,
                &own,
                ListFilter {
                    kind: None,
                    requests,
                    blocked: false,
                },
            )?)
        })
        .expect("list")
}

/// Waits until `done` holds, polling; panics with `what` after [`PATIENCE`].
async fn eventually(what: &str, done: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while !done() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "waited in vain for {what}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn state_of(found: &[messages::PeerMessage], text: &str) -> Option<DeliveryState> {
    found
        .iter()
        .find(|m| m.text.as_deref() == Some(text))
        .and_then(|m| m.delivery)
}

fn reason_of(found: &[messages::PeerMessage], text: &str) -> Option<String> {
    found
        .iter()
        .find(|m| m.text.as_deref() == Some(text))
        .and_then(|m| m.failed_reason.clone())
}

fn rows_from(device: &ChatDevice, sender: &ChatDevice) -> (i64, i64) {
    let sender = sender.me.vault_hex.clone();
    device
        .db
        .read_blocking(move |r| {
            let messages = r
                .query_row(
                    "SELECT COUNT(*) FROM chat_peer_messages WHERE sender_vault = ?1",
                    params![sender],
                    |row| row.get(0),
                )?
                .unwrap_or_default();
            let attachments = r
                .query_row(
                    "SELECT COUNT(*) FROM chat_attachments a \
                     JOIN chat_peer_messages m ON m.id = a.message_id WHERE m.sender_vault = ?1",
                    params![sender],
                    |row| row.get(0),
                )?
                .unwrap_or_default();
            Ok((messages, attachments))
        })
        .expect("count")
}

fn outbox_rows(device: &ChatDevice) -> i64 {
    device
        .db
        .read_blocking(|r| {
            Ok(r.query_row(
                "SELECT COUNT(*) FROM chat_outbox_no_sync",
                params![],
                |row| row.get(0),
            )?
            .unwrap_or_default())
        })
        .expect("outbox")
}

fn count(device: &ChatDevice, sql: &'static str, value: String) -> i64 {
    device
        .db
        .read_blocking(move |r| {
            Ok(r.query_row(sql, params![value], |row| row.get(0))?
                .unwrap_or(0))
        })
        .expect("count")
}

/// `peer` knocks on `device` as if its message had arrived: a request with its card.
fn knock(device: &ChatDevice, peer: &ChatDevice) {
    let (own, vault, card) = (
        device.me.vault_hex.clone(),
        peer.me.vault_hex.clone(),
        peer.card(),
    );
    device
        .db
        .write_blocking(move |tx| {
            let now = now_ms();
            let thread = store::open_direct(tx, &own, &vault, now)?;
            store::mark_request(tx, thread, &vault, &card, now)?;
            Ok(())
        })
        .expect("knock");
}

fn switch_off(device: &ChatDevice) {
    device
        .db
        .write_blocking(|tx| Ok(settings::set_allow_strangers(tx, false)?))
        .expect("switch off");
}
