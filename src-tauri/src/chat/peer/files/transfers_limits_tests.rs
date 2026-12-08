//! The size limits for messages and attachments and when nothing is sent.

use super::*;
use crate::chat::peer::settings;
use crate::storage::query::Query;

#[test]
fn one_message_cannot_exceed_the_aggregate_file_size_limit() {
    assert_eq!(
        remaining_message_limit(0).expect("empty selection"),
        MAX_MESSAGE_PLAINTEXT
    );
    assert_eq!(
        remaining_message_limit(MAX_MESSAGE_PLAINTEXT - 1).expect("one byte left"),
        1
    );
    assert_eq!(
        remaining_message_limit(MAX_MESSAGE_PLAINTEXT).expect("limit reached"),
        0
    );
    assert!(remaining_message_limit(MAX_MESSAGE_PLAINTEXT + 1).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_above_the_limit_waits_for_the_user_and_a_gone_one_says_so() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[url]).await;
    anna.enable_files(&blossom.url, None);
    let ben_files = ben.enable_files(&blossom.url, None);
    let device = ben_files.device;
    ben.db
        .write_blocking(move |tx| Ok(settings::set_auto_limit(tx, device, 10)?))
        .expect("limit");
    anna.start().await;
    ben.start().await;

    send_file(&anna, &ben, "groß", PLAN).await.expect("send");
    let at_ben = ben
        .wait_for(&anna, "pending", |m| {
            file_state(m).as_deref() == Some("pending")
        })
        .await;
    let id = attachment_id(&at_ben);
    assert_eq!(stored(&ben, &id).await, None);
    ben_files.download(&id).await.expect("download on request");
    assert_eq!(stored(&ben, &id).await.as_deref(), Some(PLAN));

    // A second file whose blob is deleted before Ben asks for it.
    send_file(&anna, &ben, "weg", b"gone soon, larger than the limit")
        .await
        .expect("send");
    let at_ben = ben
        .wait_for(&anna, "the second pending", |m| {
            m.iter()
                .filter(|m| {
                    m.attachments.first().and_then(|a| a.state.as_deref()) == Some("pending")
                })
                .count()
                == 1
        })
        .await;
    let second = at_ben
        .iter()
        .find(|m| m.text.as_deref() == Some("weg"))
        .expect("second");
    let blob = anna
        .db
        .read_blocking(|r| {
            r.query_row(
                "SELECT blob_sha256, upload_secret FROM chat_blobs_no_sync WHERE uploaded_at = \
                   (SELECT MAX(uploaded_at) FROM chat_blobs_no_sync)",
                params![],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?)),
            )
        })
        .expect("blob row")
        .expect("a blob");
    let signer = Keys::new(nostr::key::SecretKey::from_slice(&blob.1).expect("secret"));
    Server::new(
        &blossom.url,
        &crate::remote_storage::address::SystemResolver,
    )
    .await
    .expect("server")
    .delete(
        &signer,
        &blob.0,
        &crate::remote_storage::address::SystemResolver,
    )
    .await
    .expect("delete with the kept upload key");
    ben_files
        .download(&second.attachments[0].id)
        .await
        .expect("gone is no error");
    let at_ben = ben.messages_with(&anna);
    let second = at_ben
        .iter()
        .find(|m| m.text.as_deref() == Some("weg"))
        .expect("second");
    assert_eq!(second.attachments[0].state.as_deref(), Some("gone"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_oversized_attachment_is_rejected_before_downloading() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[url]).await;
    anna.enable_files(&blossom.url, None);
    let ben_files = ben.enable_files(&blossom.url, None);
    let device = ben_files.device;
    ben.db
        .write_blocking(move |tx| Ok(settings::set_auto_limit(tx, device, 0)?))
        .expect("limit");
    anna.start().await;
    ben.start().await;

    send_file(&anna, &ben, "too large", PLAN)
        .await
        .expect("send");
    let messages = ben
        .wait_for(&anna, "pending attachment", |messages| {
            file_state(messages).as_deref() == Some("pending")
        })
        .await;
    let id = attachment_id(&messages);
    let id_for_update = id.clone();
    ben.db
        .write_blocking(move |tx| {
            tx.execute(
                "UPDATE chat_attachments SET size = ?1 WHERE id = ?2",
                params![(crypto::MAX_PLAINTEXT + 1) as i64, id_for_update],
            )?;
            Ok(())
        })
        .expect("tamper with the remote size");
    let before = blossom.log().len();

    let error = ben_files.download(&id).await.expect_err("over the limit");
    assert!(error.to_string().contains("chat.file.tooLarge"));
    assert_eq!(blossom.log().len(), before, "no download request is sent");
    let failed = ben.messages_with(&anna);
    let attachment = failed
        .iter()
        .flat_map(|message| &message.attachments)
        .find(|attachment| attachment.id == id)
        .expect("attachment remains visible");
    assert_eq!(attachment.state.as_deref(), Some("failed"));
    assert_eq!(attachment.error.as_deref(), Some("chat.file.tooLarge"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_server_or_over_its_limit_nothing_is_sent() {
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[]).await;
    let files = anna.enable_files(&blossom.url, None);
    anna.db
        .write_blocking(|tx| Ok(settings::set_blossom_server(tx, None)?))
        .expect("no server");
    let refused = send_file(&anna, &ben, "x", PLAN)
        .await
        .expect_err("no server");
    assert!(
        refused.to_string().contains("chat.file.noServer"),
        "{refused}"
    );

    let server = blossom.url.clone();
    anna.db
        .write_blocking(move |tx| Ok(settings::set_blossom_server(tx, Some(&server))?))
        .expect("server");
    blossom.limit(10, "free accounts take 10 bytes");
    let refused = send_file(&anna, &ben, "x", PLAN)
        .await
        .expect_err("too large");
    assert!(refused.to_string().contains("blossom:413"), "{refused}");
    assert!(
        refused.to_string().contains("free accounts take 10 bytes"),
        "the server's reason is shown: {refused}"
    );
    assert!(anna.messages_with(&ben).is_empty(), "no message queued");
    drop(files);
}
