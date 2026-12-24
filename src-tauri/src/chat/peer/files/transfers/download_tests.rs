//! Downloading a message file (spec 072 research R2 as amended 2026-12-23): the automatic limit,
//! an unpacking that was cut off and a message deleted while its file was on the way.

use super::*;
use crate::chat::peer::files::test_server::BlossomTestServer;
use crate::chat::peer::files::transfers::Picked;
use crate::chat::peer::test_support::{two_vaults, ChatDevice};
use crate::chat::peer::{ids, store};

/// A message of `anna` that went as a message file carrying one file: the files of the vault, and
/// the ids of the message, the message file and the carried file.
async fn sent_message_file(
    anna: &ChatDevice,
    ben: &ChatDevice,
    blossom: &BlossomTestServer,
) -> (Arc<ChatFiles>, Uuid, String, String) {
    let files = anna.enable_files(&blossom.url, None);
    let (own, peer) = (anna.me.vault_hex.clone(), ben.me.vault_hex.clone());
    let thread = anna
        .db
        .write_blocking(move |tx| Ok(store::open_direct(tx, &own, &peer, now_ms())?))
        .expect("open");
    let file = Picked::in_memory("a.pdf", "application/pdf", vec![1; 3], false);
    let message = files
        .send(&anna.me, thread, "e1", &"wort ".repeat(20_000), vec![file])
        .await
        .expect("send");
    let id = |index| ids::attachment_id(message, index).to_string();
    (files, message, id(0), id(1))
}

fn execute(device: &ChatDevice, sql: &'static str, id: String) {
    device
        .db
        .write_blocking(move |tx| {
            tx.execute(sql, params![id])?;
            Ok(())
        })
        .expect("write");
}

/// `attachment id -> state` of this device; `None` for no row in either table.
fn state(device: &ChatDevice, id: &str) -> Option<Option<String>> {
    let id = id.to_owned();
    device
        .db
        .read_blocking(move |r| {
            r.query_row(
                "SELECT f.state FROM chat_attachments a \
                 LEFT JOIN chat_attachment_files_no_sync f ON f.attachment_id = a.id \
                 WHERE a.id = ?1",
                params![id],
                |row| row.get::<_, Option<String>>(0),
            )
        })
        .expect("read")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_file_is_downloaded_above_a_small_limit_but_not_when_the_user_chose_never() {
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[]).await;
    let (files, _, message_file, carried) = sent_message_file(&anna, &ben, &blossom).await;
    let device = files.device;

    for (limit, expected) in [(0, "pending"), (1, "stored")] {
        anna.db
            .write_blocking(move |tx| {
                tx.execute("DELETE FROM chat_attachment_files_no_sync", params![])?;
                Ok(settings::set_auto_limit(tx, device, limit)?)
            })
            .expect("limit");

        files.download_due(false).await.expect("due");

        assert_eq!(state(&anna, &message_file), Some(Some(expected.into())));
        assert_eq!(state(&anna, &carried), Some(Some("pending".into())));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_deleted_during_the_download_gets_no_carried_files_back() {
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[]).await;
    let (files, message, message_file, carried) = sent_message_file(&anna, &ben, &blossom).await;
    let delete_carried = "DELETE FROM chat_attachments WHERE id = ?1";

    execute(&anna, delete_carried, carried.clone());
    files.download(&message_file).await.expect("download");
    assert!(state(&anna, &carried).is_some(), "the message is there");

    execute(&anna, delete_carried, carried.clone());
    execute(
        &anna,
        "DELETE FROM chat_peer_messages WHERE id = ?1",
        message.to_string(),
    );
    files.download(&message_file).await.expect("download");
    assert_eq!(state(&anna, &carried), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_held_message_file_is_unpacked_without_asking_the_server() {
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[]).await;
    let (files, _, message_file, carried) = sent_message_file(&anna, &ben, &blossom).await;
    execute(
        &anna,
        "DELETE FROM chat_attachments WHERE id = ?1",
        carried.clone(),
    );
    let asked = blossom.log().len();

    files.download(&message_file).await.expect("download");

    assert!(state(&anna, &carried).is_some(), "the carried file is back");
    assert_eq!(blossom.log().len(), asked, "the own copy was enough");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_of_a_message_that_is_gone_are_not_downloaded() {
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[]).await;
    let (files, message, _, carried) = sent_message_file(&anna, &ben, &blossom).await;
    execute(
        &anna,
        "DELETE FROM chat_attachment_files_no_sync WHERE attachment_id = ?1",
        carried.clone(),
    );
    execute(
        &anna,
        "DELETE FROM chat_peer_messages WHERE id = ?1",
        message.to_string(),
    );

    files.download_due(false).await.expect("due");

    assert_eq!(state(&anna, &carried), Some(None), "not looked at");
}
