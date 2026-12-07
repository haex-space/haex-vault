//! Concurrent sends with one event id and the signing of uploads with the upload key.

use super::*;
use crate::chat::peer::delivery::now_ms;
use crate::chat::peer::files::upload_key;
use crate::chat::peer::files::upload_key::Resolved;
use crate::passwords::service::PasswordsService;
use crate::storage::query::Query;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_sends_with_one_event_id_only_upload_once() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[url]).await;
    anna.enable_files(&blossom.url, None);
    ben.enable_files(&blossom.url, None);
    anna.start().await;
    ben.start().await;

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

    let barrier = Arc::new(Barrier::new(2));
    let source = |bytes: &'static [u8]| {
        let barrier = Arc::clone(&barrier);
        let first_open = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let first = Arc::clone(&first_open);
        Source::opened_by(move || {
            if first.swap(false, std::sync::atomic::Ordering::SeqCst) {
                barrier.wait();
            }
            Ok(Box::new(std::io::Cursor::new(bytes)) as Box<dyn Read + Send>)
        })
    };
    let (files, me, event) = (
        anna.session.files.get().expect("files").clone(),
        anna.me.clone(),
        crate::chat::peer::envelope::new_event_id(),
    );
    let first = {
        let (files, me, event) = (Arc::clone(&files), me.clone(), event.clone());
        let file = Picked {
            name: "First.txt".into(),
            mime: "text/plain".into(),
            source: source(b"first"),
            inline: false,
        };
        tokio::spawn(async move { files.send(&me, thread, &event, "", vec![file]).await })
    };
    let second = {
        let file = Picked {
            name: "Second.txt".into(),
            mime: "text/plain".into(),
            source: source(b"second"),
            inline: false,
        };
        tokio::spawn(async move { files.send(&me, thread, &event, "", vec![file]).await })
    };

    let first_id = first.await.expect("first task").expect("first send");
    let second_id = second.await.expect("second task").expect("second send");
    assert_eq!(
        first_id, second_id,
        "an idempotent retry returns the queued id"
    );
    assert_eq!(
        blossom
            .log()
            .iter()
            .filter(|entry| entry.method == "PUT")
            .count(),
        1,
        "the concurrent retry must not upload a second attachment"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn uploads_are_signed_with_the_upload_key_and_a_missing_key_stops_the_send() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[url]).await;
    let files = anna.enable_files(&blossom.url, None);
    ben.enable_files(&blossom.url, None);
    anna.start().await;
    ben.start().await;
    let passwords = PasswordsService::new(anna.db.clone());
    let entry = upload_key::create(&anna.db).await.expect("an upload key");

    send_file(&anna, &ben, "Hier der Plan", PLAN)
        .await
        .expect("send");
    let (blob, signer, secret, key_entry) = anna
        .db
        .read_blocking(|r| {
            r.query_row(
                "SELECT blob_sha256, signer, upload_secret, key_entry_id FROM chat_blobs_no_sync",
                params![],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<Vec<u8>>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                    ))
                },
            )
        })
        .expect("blob row")
        .expect("a blob");
    assert_eq!(
        secret, None,
        "the key's only copy is in the password manager"
    );
    assert_eq!(key_entry.as_deref(), Some(entry.as_str()));
    let Resolved::Ready(keys, _) = upload_key::resolve(&passwords, &anna.db)
        .await
        .expect("resolve")
    else {
        panic!("the key is ready");
    };
    assert_eq!(signer, keys.public_key().to_hex());
    upload_key::remove(&anna.db).await.expect("unset the key");
    let updated_at = passwords
        .get_item(&Caller::User, entry.clone())
        .await
        .expect("read the key entry")
        .header
        .updated_at
        .expect("entry version");
    let rotated_at = passwords
        .update_item(
            &Caller::User,
            &[],
            entry.clone(),
            updated_at,
            ItemPatch {
                password: Patch::Set(Keys::generate().secret_key().to_secret_hex()),
                ..ItemPatch::default()
            },
        )
        .await
        .expect("replace the entry's secret");
    let orphan = blob.clone();
    anna.db
        .write(move |tx| {
            tx.execute(
                "UPDATE chat_blobs_no_sync SET attachment_id = 'orphan-cleanup:upload-key' \
                 WHERE blob_sha256 = ?1",
                params![orphan],
            )?;
            Ok(())
        })
        .await
        .expect("mark the uploaded file for retry");
    files.retry_orphan_deletes().await.expect("try the new key");
    assert!(blossom.has(&blob), "a different key cannot delete the blob");
    assert_eq!(orphan_rows(&files).await, 1, "the deletion stays queued");
    passwords
        .update_item(
            &Caller::User,
            &[],
            entry.clone(),
            rotated_at,
            ItemPatch {
                password: Patch::Set(keys.secret_key().to_secret_hex()),
                ..ItemPatch::default()
            },
        )
        .await
        .expect("restore the original signing key");
    files
        .retry_orphan_deletes()
        .await
        .expect("retry the deletion once the original key is available");
    assert!(!blossom.has(&blob));
    assert_eq!(orphan_rows(&files).await, 0);
    upload_key::choose(&anna.db, &entry)
        .await
        .expect("select the retained key");

    passwords
        .trash_targets(
            &Caller::User,
            vec![crate::passwords::model::Target {
                kind: crate::passwords::model::TargetKind::Item,
                id: entry,
            }],
        )
        .await
        .expect("the user trashes the entry");
    let refused = send_file(&anna, &ben, "Noch einer", PLAN).await;
    assert!(
        matches!(&refused, Err(HaexError::InvalidInput { reason }) if reason == "chat.file.keyMissing"),
        "a key that is set but gone must not fall back to a fresh one: {refused:?}"
    );
}
