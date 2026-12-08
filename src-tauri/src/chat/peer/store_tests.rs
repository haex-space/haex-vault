//! The one conversation list (spec 072 US1, FR-001, FR-002, FR-005, FR-008) over a real vault with
//! the production migrations.

use crate::contacts::card::received;
use haex_crdt::rusqlite::params;

use super::*;
use crate::contacts::card::format::{self, CardDevice, ContactCard, SignedCard, VERSION};
use crate::contacts::model::{ContactInput, Head};
use crate::contacts::service::test_support::{card_vault, TestVault};
use crate::contacts::service::Caller;
use crate::sync::keys::{self, hex};
use crate::sync::signing;

#[path = "store_deleting_tests.rs"]
mod deleting;
#[path = "store_listing_tests.rs"]
mod listing;
#[path = "store_requests_and_blocking_tests.rs"]
mod requests_and_blocking;

const BEN_SECRET: [u8; 32] = [21; 32];

fn ben_card() -> SignedCard {
    let card = ContactCard {
        version: VERSION,
        vault: signing::xonly_public_key(&BEN_SECRET).expect("a key"),
        issued_at: 1,
        list_generation: 1,
        devices: vec![CardDevice {
            device_pubkey: [3; 32],
            endpoint_id: [4; 32],
            iroh_relay: None,
        }],
        nostr_relays: vec!["wss://relay.example.org".to_owned()],
        name: "Ben Becker".to_owned(),
        values: vec![],
    };
    format::sign(card, &BEN_SECRET).expect("sign").0
}

/// A vault with a contact "Ben" holding Ben's card; answers (own vault hex, Ben's vault hex,
/// contact id).
async fn with_ben(vault: &TestVault) -> (String, String, String) {
    let contact = vault
        .service
        .create(
            &Caller::User,
            &[],
            ContactInput {
                head: Head {
                    given_name: Some("Ben".to_owned()),
                    ..Head::default()
                },
                values: vec![],
                groups: vec![],
                targets: vec![],
            },
        )
        .await
        .expect("contact");
    let contact_id = contact.id.clone();
    let card = ben_card();
    let ben = hex(&card.card.vault);
    let id = contact_id.clone();
    vault
        .db
        .write_blocking(move |tx| Ok(received::save(tx, &id, &card)?))
        .expect("card");
    let own = vault
        .db
        .read_blocking(|r| keys::vault_pubkey(r))
        .expect("read")
        .expect("vault identity");
    (hex(&own), ben, contact_id)
}

fn agent_thread(vault: &TestVault, title: &str, updated_at: i64) -> Uuid {
    let id = Uuid::new_v4();
    let title = title.to_owned();
    vault
        .db
        .write_blocking(move |tx| {
            agent_threads::insert_thread(
                tx,
                &agent_threads::ChatThread {
                    id,
                    title,
                    last_provider_id: None,
                    last_model_id: None,
                    created_at: updated_at,
                    updated_at,
                    origin: None,
                },
            )?;
            Ok(())
        })
        .expect("agent thread");
    id
}

fn peer_message(vault: &TestVault, thread: Uuid, sender: &str, text: &str, sort_at: i64) {
    let (sender, text) = (sender.to_owned(), text.to_owned());
    vault
        .db
        .write_blocking(move |tx| {
            tx.execute(
                "INSERT INTO chat_peer_messages (id, thread_id, event_id, sender_vault, \
                   sender_device, kind, text, sent_at, received_at, sort_at, inserted_by) \
                 VALUES (?1, ?2, ?3, ?4, 'dev', 'text', ?5, ?6, ?6, ?6, 'me')",
                params![
                    Uuid::new_v4().to_string(),
                    thread.to_string(),
                    Uuid::new_v4().simple().to_string(),
                    sender,
                    text,
                    sort_at
                ],
            )?;
            Ok(())
        })
        .expect("message");
}

fn list_all(vault: &TestVault, own: &str, filter: ListFilter) -> Vec<Conversation> {
    let own = own.to_owned();
    vault
        .db
        .read_blocking(move |r| Ok(list(r, &own, filter)?))
        .expect("list")
}

fn open(vault: &TestVault, own: &str, peer: &str, now: i64) -> Uuid {
    let (own, peer) = (own.to_owned(), peer.to_owned());
    vault
        .db
        .write_blocking(move |tx| Ok(open_direct(tx, &own, &peer, now)?))
        .expect("open")
}

fn request_times(vault: &TestVault, thread: Uuid) -> (Option<i64>, Option<i64>) {
    vault
        .db
        .read_blocking(move |r| {
            Ok(r.query_row(
                "SELECT request_first_at, request_last_at FROM chat_threads WHERE id = ?1",
                params![thread.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?
            .expect("thread"))
        })
        .expect("times")
}

fn knock(vault: &TestVault, thread: Uuid, peer: &str, now: i64) -> bool {
    let peer = peer.to_owned();
    vault
        .db
        .write_blocking(move |tx| Ok(mark_request(tx, thread, &peer, &ben_card(), now)?))
        .expect("knock")
}

fn requests(vault: &TestVault, own: &str) -> Vec<Conversation> {
    list_all(
        vault,
        own,
        ListFilter {
            kind: None,
            requests: true,
            blocked: false,
        },
    )
}
