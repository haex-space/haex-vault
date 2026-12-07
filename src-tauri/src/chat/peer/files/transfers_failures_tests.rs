//! How store failures, wrong blobs, failed sends and failed deletions are cleaned up and remembered.

use super::*;
use crate::chat::peer::delivery::now_ms;
use crate::chat::peer::files::blossom::UploadBody;
use crate::chat::peer::ids;
use crate::chat::peer::settings;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_store_failure_marks_the_attachment_failed() {
    use crate::chat::peer::files::store::ChatFileStore;
    use crate::chat::peer::files::transfers::ChatFiles;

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

    send_file(&anna, &ben, "cannot store", PLAN)
        .await
        .expect("send");
    let messages = ben
        .wait_for(&anna, "pending attachment", |messages| {
            file_state(messages).as_deref() == Some("pending")
        })
        .await;
    let id = attachment_id(&messages);

    // ChatFileStore creates this path as a directory; an existing file forces that operation to
    // fail without relying on process-specific permissions.
    let blocked_path = tempfile::NamedTempFile::new().expect("blocking file");
    let db = ben.db.clone();
    let store = ChatFileStore::new(blocked_path.path(), Arc::new(move || Ok(db.clone())))
        .expect("store setup");
    let files = ChatFiles {
        db: ben.db.clone(),
        store,
        resolver: Arc::new(crate::remote_storage::address::SystemResolver),
        progress: None,
        wake: tokio::sync::Notify::new(),
        device: ben_files.device,
    };

    assert!(files.download(&id).await.is_err(), "store write fails");
    let failed = ben.messages_with(&anna);
    let attachment = failed
        .iter()
        .flat_map(|message| &message.attachments)
        .find(|attachment| attachment.id == id)
        .expect("attachment remains visible");
    assert_eq!(attachment.state.as_deref(), Some("failed"));
    assert_eq!(attachment.error.as_deref(), Some("chat.file.storeFailed"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_blob_that_is_not_the_named_one_is_dropped_and_leaves_no_file() {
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

    send_file(&anna, &ben, "kaputt", PLAN).await.expect("send");
    let at_ben = ben
        .wait_for(&anna, "pending", |m| {
            file_state(m).as_deref() == Some("pending")
        })
        .await;
    let id = attachment_id(&at_ben);
    let blob = blossom
        .log()
        .into_iter()
        .find(|logged| logged.method == "PUT")
        .map(|put| hex(&Sha256::digest(&put.body)))
        .expect("the upload");
    blossom.tamper(&blob);

    let error = ben_files.download(&id).await.expect_err("damaged");
    assert!(error.to_string().contains("chat.file.damaged"), "{error}");
    assert_eq!(stored(&ben, &id).await, None, "no file shows");
    let at_ben = ben.messages_with(&anna);
    assert_eq!(file_state(&at_ben).as_deref(), Some("failed"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_send_that_fails_after_a_copy_was_kept_deletes_the_copies() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[url]).await;
    anna.enable_files(&blossom.url, None);
    ben.enable_files(&blossom.url, None);
    anna.start().await;
    ben.start().await;

    let opened = Arc::new(Mutex::new(0_u32));
    let counted = Arc::clone(&opened);
    // The second file grows between the upload and its own copy, after the first copy was kept.
    let growing = Source::opened_by(move || {
        let mut times = counted.lock().expect("count");
        *times += 1;
        let mut bytes = b"second file".to_vec();
        if *times > 2 {
            bytes.extend_from_slice(b" and more");
        }
        Ok(Box::new(std::io::Cursor::new(bytes)) as Box<dyn Read + Send>)
    });
    let files = vec![
        picked(PLAN),
        Picked {
            name: "Two.txt".into(),
            mime: "text/plain".into(),
            source: growing,
            inline: false,
        },
    ];
    let thread = anna.thread_with(&ben);
    let (own, peer) = (anna.me.vault_hex.clone(), ben.me.vault_hex.clone());
    anna.db
        .write_blocking(move |tx| {
            Ok(crate::chat::peer::store::open_direct(
                tx,
                &own,
                &peer,
                now_ms(),
            )?)
        })
        .expect("open");
    let chat_files = anna.session.files.get().expect("files").clone();
    let event = crate::chat::peer::envelope::new_event_id();
    let error = chat_files
        .send(&anna.me, thread, &event, "", files)
        .await
        .expect_err("the grown file is not sent");
    assert!(error.to_string().contains("chat.file.changed"), "{error}");
    assert!(anna.messages_with(&ben).is_empty(), "no message was queued");

    let message = ids::message_id(thread, &anna.me.vault_hex, &event);
    for index in 0..2 {
        let id = ids::attachment_id(message, index).to_string();
        assert_eq!(
            stored(&anna, &id).await,
            None,
            "file {index} left a copy nothing refers to"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deletion_that_fails_is_remembered_and_done_when_the_server_is_back() {
    let blossom = BlossomTestServer::start().await;
    let (anna, _ben) = two_vaults(&[]).await;
    let files = anna.enable_files(&blossom.url, None);
    let keys = Keys::generate();
    let live = Server::new(&blossom.url, &SystemResolver)
        .await
        .expect("server");
    let blob = b"ciphertext of a message that was never queued".to_vec();
    let descriptor = live
        .upload(&keys, UploadBody::whole(blob), &SystemResolver, &mut |_| {})
        .await
        .expect("upload");
    assert!(blossom.has(&descriptor.sha256));

    // Nothing listens at the other address: the deletion fails and is kept.
    let gone = Server::new("http://127.0.0.1:1/", &SystemResolver)
        .await
        .expect("server");
    files
        .delete_unqueued(&gone, &[(keys.clone(), descriptor.sha256.clone(), None)])
        .await;
    assert_eq!(orphan_rows(&files).await, 1);
    assert!(blossom.has(&descriptor.sha256), "the blob is still there");

    // The same row for the server that is back.
    let (hash, address, signer, secret) = (
        descriptor.sha256.clone(),
        blossom.url.clone(),
        keys.public_key().to_hex(),
        keys.secret_key().to_secret_bytes().to_vec(),
    );
    files
        .db
        .write(move |tx| {
            tx.execute(
                "UPDATE chat_blobs_no_sync SET server = ?2, signer = ?3, upload_secret = ?4 \
                 WHERE blob_sha256 = ?1",
                params![hash, address, signer, secret],
            )?;
            Ok(())
        })
        .await
        .expect("row");
    files.retry_orphan_deletes().await.expect("retry");
    assert!(!blossom.has(&descriptor.sha256), "the retry deleted it");
    assert_eq!(orphan_rows(&files).await, 0, "and forgot it");
}
