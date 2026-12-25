//! Sharing a large file from the chat and using its card (spec 125 US1): two vaults with real file
//! connections. The message goes from outbox to inbox by hand, as no Nostr-Relay is needed here.

use std::sync::Arc;

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::{resolve, share_files, size_text, ChatShareResolved, ShareFiles};
use crate::chat::peer::envelope::Envelope;
use crate::chat::peer::messages::{self, Page, PeerMessage};
use crate::chat::peer::session::Me;
use crate::chat::peer::store::{self, ListFilter};
use crate::chat::peer::{ids, outbox, receive};
use crate::error::Result;
use crate::files::local::OwnPlaces;
use crate::files::peer::contact_tests::links_of;
use crate::files::peer::test_support::{store_card, Device};
use crate::files::share::store::{all_shares, delete_grant, set_served};
use crate::files::share::{FileShareItemKind, FileShareLevel};
use crate::storage::query::Query;
use crate::sync::keys::hex;
use crate::sync::test_support::Member;

const EVENT: &str = "00000000000000000000000000000001";

fn me(device: &Device) -> Me {
    Me::new(
        device.member.vault,
        device.member.keys.clone(),
        device.uuid.clone(),
        device.member.installation,
    )
}

/// Anna and Ben, contacts of each other, and Anna's conversation with Ben.
async fn two_vaults() -> (Device, Device, Uuid) {
    let anna = Device::of(Member::genesis()).await;
    let ben = Device::of(Member::genesis()).await;
    store_card(&anna, &ben).await;
    store_card(&ben, &anna).await;
    let (own, peer) = (me(&anna).vault_hex, me(&ben).vault_hex);
    let thread = anna
        .db
        .write_blocking(move |tx| Ok(store::open_direct(tx, &own, &peer, 1)?))
        .expect("conversation");
    (anna, ben, thread)
}

async fn share(anna: &Device, thread_id: Uuid, event_id: &str, paths: &[&str]) -> Result<Uuid> {
    let own = OwnPlaces::new(vec![anna.own_place()]);
    let request = ShareFiles {
        thread_id,
        event_id: event_id.to_owned(),
        paths: paths
            .iter()
            .map(|path| anna.root().join(path).to_string_lossy().into_owned())
            .collect(),
        locale: "de".to_owned(),
    };
    share_files(&anna.db, &me(anna), &own, request, 5).await
}

fn listed(device: &Device, thread: Uuid) -> Vec<PeerMessage> {
    let own = me(device).vault_hex;
    device
        .db
        .read_blocking(move |q| Ok(messages::list(q, &own, thread, Page::default())?))
        .expect("messages")
}

/// How many shares, grants, messages and outbox rows `device` has.
fn written(device: &Device) -> [i64; 4] {
    [
        "haex_file_shares",
        "haex_file_share_grants",
        "chat_peer_messages",
        "chat_outbox_no_sync",
    ]
    .map(|table| {
        device
            .db
            .read_blocking(move |q| {
                Ok(
                    q.query_row(&format!("SELECT COUNT(*) FROM {table}"), &[], |row| {
                        row.get::<_, i64>(0)
                    })?
                    .unwrap_or_default(),
                )
            })
            .expect("count")
    })
}

/// Hands the one queued message of `from` to `to`; answers `to`'s id of its first share card.
fn deliver(from: &Device, to: &Device, thread: Uuid) -> Uuid {
    let entries = from
        .db
        .read_blocking(|q| Ok(outbox::due(q, i64::MAX - 1)?))
        .expect("outbox");
    assert_eq!(entries.len(), 1, "one message is queued");
    let envelope: Envelope = serde_json::from_str(&entries[0].rumor.content).expect("envelope");
    let receiver = me(to);
    to.db
        .write_blocking(move |tx| {
            Ok(receive::message(
                tx,
                receiver.receiver(),
                "dev",
                &envelope,
                6,
            )?)
        })
        .expect("store")
        .expect("a direct message");
    listed(to, thread)[0].shares[0].id.parse().expect("uuid")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_file_is_shared_and_its_card_leads_the_other_vault_to_it() {
    let (anna, ben, thread) = two_vaults().await;
    anna.write("Filme/Urlaub.mp4", b"mp4");
    anna.write("Filme/privat.mp4", b"private");
    share(&anna, thread, EVENT, &["Filme/Urlaub.mp4"])
        .await
        .expect("share");

    let sent = &listed(&anna, thread)[0];
    assert!(sent.text.is_some(), "for a window that shows no cards");
    assert_eq!(sent.shares[0].name.as_deref(), Some("Urlaub.mp4"));
    assert_eq!(sent.shares[0].size, 3);
    assert_eq!(sent.shares[0].active, Some(true));
    let own = me(&anna).vault_hex;
    let list = anna
        .db
        .read_blocking(move |q| Ok(store::list(q, &own, ListFilter::default())?))
        .expect("conversations");
    assert_eq!(
        list[0].last_text.as_deref(),
        Some("Dateifreigabe: Urlaub.mp4 (0,0 MB)"),
        "without the hint for older versions"
    );

    let card = deliver(&anna, &ben, thread);
    let got = &listed(&ben, thread)[0];
    assert!(got.attachments.is_empty(), "nothing to download: {got:?}");
    assert_eq!(got.shares[0].active, None);

    let links = Arc::new(links_of(&ben, &anna).await);
    let found = resolve(&ben.db, Arc::clone(&links), card)
        .await
        .expect("resolve");
    let ChatShareResolved::Ready { storage_id, path } = found else {
        panic!("the card leads to the file, got {found:?}");
    };
    assert!(storage_id.starts_with("share:"), "{storage_id}");
    assert_eq!(path, "/Urlaub.mp4");

    // Ended on the connection that is open.
    anna.revoke(&got.shares[0].share_id, ben.member.vault);
    assert_eq!(listed(&anna, thread)[0].shares[0].active, Some(false));
    assert_eq!(
        resolve(&ben.db, links, card).await.expect("resolve"),
        ChatShareResolved::NotShared
    );
    // Ended before the connection: Anna's device closes it in the handshake.
    let links = Arc::new(links_of(&ben, &anna).await);
    assert_eq!(
        resolve(&ben.db, links, card).await.expect("resolve"),
        ChatShareResolved::NotShared
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_card_tells_an_unreachable_sender_and_a_lost_contact_apart() {
    let (anna, ben, thread) = two_vaults().await;
    anna.write("Filme/Urlaub.mp4", b"mp4");
    share(&anna, thread, EVENT, &["Filme/Urlaub.mp4"])
        .await
        .expect("share");
    let card = deliver(&anna, &ben, thread);
    let links = Arc::new(links_of(&ben, &anna).await);

    // The card names a device that Anna's stored card does not know (yet).
    ben.db
        .write_blocking(move |tx| {
            tx.execute(
                "UPDATE chat_attachments SET share_device = ?2 WHERE id = ?1",
                params![card.to_string(), "0".repeat(64)],
            )?;
            Ok(())
        })
        .expect("another device");
    assert_eq!(
        resolve(&ben.db, Arc::clone(&links), card)
            .await
            .expect("resolve"),
        ChatShareResolved::Unreachable
    );

    ben.db
        .write_blocking(|tx| {
            tx.execute("DELETE FROM haex_contacts_cards", &[])?;
            Ok(())
        })
        .expect("forget");
    assert_eq!(
        resolve(&ben.db, links, card).await.expect("resolve"),
        ChatShareResolved::NoContact
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_sends_once_and_two_files_get_a_card_each() {
    let (anna, _ben, thread) = two_vaults().await;
    anna.write("a.mp4", b"a");
    let b = anna.write("b.mp4", b"bb");
    let paths = ["a.mp4", "b.mp4", "a.mp4"];
    let first = share(&anna, thread, EVENT, &paths).await.expect("share");
    std::fs::remove_file(b).expect("remove");
    let again = share(&anna, thread, EVENT, &paths).await.expect("retry");
    assert_eq!(first, again);
    assert_eq!(written(&anna), [2, 2, 1, 1]);
    let names: Vec<_> = listed(&anna, thread)[0]
        .shares
        .iter()
        .filter_map(|card| card.name.clone())
        .collect();
    assert_eq!(names, ["a.mp4", "b.mp4"], "in the order picked");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_calls_with_one_key_give_access_only_to_the_file_of_the_message() {
    let (anna, _ben, thread) = two_vaults().await;
    anna.write("a.mp4", b"a");
    anna.write("b.mp4", b"b");
    let (first, second) = tokio::join!(
        share(&anna, thread, EVENT, &["a.mp4"]),
        share(&anna, thread, EVENT, &["b.mp4"])
    );
    assert_eq!(first.expect("one"), second.expect("the other"));
    assert_eq!(written(&anna), [1, 1, 1, 1]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_path_shared_as_a_folder_is_refused() {
    let (anna, _ben, thread) = two_vaults().await;
    let was_folder = anna.write("Filme", b"now a file");
    anna.share(&was_folder, FileShareItemKind::Folder, "Filme");
    let error = share(&anna, thread, EVENT, &["Filme"])
        .await
        .expect_err("a folder share")
        .to_string();
    assert!(error.contains("chat.share.notAFile"), "{error}");
    assert_eq!(written(&anna), [1, 0, 0, 0]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_with_a_blank_name_still_gets_a_card() {
    let (anna, ben, thread) = two_vaults().await;
    anna.write("\u{a0}", b"x");
    share(&anna, thread, EVENT, &["\u{a0}"])
        .await
        .expect("share");
    deliver(&anna, &ben, thread);
    let got = &listed(&ben, thread)[0];
    assert_eq!(got.shares[0].name.as_deref(), Some("file"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refusal_writes_nothing() {
    let (anna, _ben, thread) = two_vaults().await;
    anna.write("a.mp4", b"a");
    anna.write("haex-own/vault.db", b"db");
    std::fs::create_dir(anna.root().join("Ordner")).expect("folder");
    let own = me(&anna).vault_hex;
    let note = anna
        .db
        .write_blocking(move |tx| Ok(store::open_note(tx, &own, 1)?))
        .expect("notes");
    let own = me(&anna).vault_hex;
    let stranger = anna
        .db
        .write_blocking(move |tx| Ok(store::open_direct(tx, &own, &"e5".repeat(32), 1)?))
        .expect("conversation");
    assert_ne!(
        note,
        ids::direct_thread_id(&"e5".repeat(32), &me(&anna).vault_hex)
    );

    let many = vec!["a.mp4"; 11];
    for (thread, paths, reason) in [
        (note, &["a.mp4"][..], "chat.share.directOnly"),
        (stranger, &["a.mp4"], "chat.share.noCard"),
        (thread, &[], "chat.share.tooMany"),
        (thread, &many, "chat.share.tooMany"),
        (thread, &["a.mp4", "Ordner"], "chat.share.notAFile"),
        (thread, &["a.mp4", "fehlt"], "chat.file.unreadable"),
        (thread, &["haex-own/vault.db"], "chat.share.ownData"),
    ] {
        let error = share(&anna, thread, EVENT, paths)
            .await
            .expect_err(reason)
            .to_string();
        assert!(error.contains(reason), "{reason}: {error}");
        assert_eq!(written(&anna), [0; 4], "{reason}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_that_cannot_be_queued_leaves_no_new_access() {
    let (anna, ben, thread) = two_vaults().await;
    let film = anna.write("a.mp4", b"a");
    let id = anna.share(&film, FileShareItemKind::File, "a.mp4");
    anna.grant(&id, [0xc3; 32], FileShareLevel::Read);
    // Every message carries the own card; without one queueing fails after the grant.
    anna.db
        .write_blocking(|tx| {
            tx.execute("DELETE FROM haex_contacts_own_card", &[])?;
            Ok(())
        })
        .expect("no own card");
    share(&anna, thread, EVENT, &["a.mp4"])
        .await
        .expect_err("not queued");
    assert_eq!(written(&anna), [1, 1, 0, 0]);
    let vault = me(&ben).vault_hex;
    let level = anna
        .db
        .read_blocking(move |q| {
            assert_eq!(all_shares(q)?.len(), 1);
            Ok(crate::files::share::store::grant_for(q, &id, &vault)?)
        })
        .expect("read");
    assert_eq!(level, None);
}

#[test]
fn sizes_read_as_the_language_writes_them() {
    const MB: u64 = 1024 * 1024;
    assert_eq!(size_text("de-DE", 8 * 1024 * MB), "8,0 GB");
    assert_eq!(size_text("en", 1536 * MB), "1.5 GB");
    assert_eq!(size_text("en", 250 * MB), "250.0 MB");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_card_says_that_the_serving_device_does_not_know_of_the_end_yet() {
    let (anna, ben, thread) = two_vaults().await;
    anna.write("Filme/Urlaub.mp4", b"mp4");
    share(&anna, thread, EVENT, &["Filme/Urlaub.mp4"])
        .await
        .expect("share");
    let card = || {
        let card = listed(&anna, thread).remove(0).shares.remove(0);
        (card.active, card.ending)
    };
    assert_eq!(card(), (Some(true), false));

    // As another own device writes it: ahead of what the serving device confirmed.
    const LATER: &str = "2099-01-01T00:00:00.000Z";
    let id = listed(&anna, thread)[0].shares[0].share_id.clone();
    let (share, vault) = (id.clone(), hex(&ben.member.vault));
    anna.db
        .write_blocking(move |tx| Ok(delete_grant(tx, &share, &vault, LATER)?))
        .expect("end");
    assert_eq!(card(), (Some(false), true));

    anna.db
        .write_blocking(move |tx| Ok(set_served(tx, &id, LATER)?))
        .expect("confirm");
    assert_eq!(card(), (Some(false), false));
}
