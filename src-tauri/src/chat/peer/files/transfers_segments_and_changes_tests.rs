//! Files of many segments and files that change or grow while they are sent.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_of_many_segments_goes_through_the_streams_intact() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[url]).await;
    anna.enable_files(&blossom.url, None);
    ben.enable_files(&blossom.url, None);
    anna.start().await;
    ben.start().await;

    let data = many_segments();
    send_file(&anna, &ben, "viel", &data).await.expect("send");
    let at_anna = anna.messages_with(&ben);
    let id = attachment_id(&at_anna);
    assert!(stored(&anna, &id).await.as_deref() == Some(data.as_slice()));

    let at_ben = ben
        .wait_for(&anna, "the file at Ben", |m| {
            file_state(m).as_deref() == Some("stored")
        })
        .await;
    assert_eq!(at_ben[0].attachments[0].size, data.len() as i64);
    assert!(stored(&ben, &id).await.as_deref() == Some(data.as_slice()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_that_changes_between_the_passes_is_not_sent() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[url]).await;
    anna.enable_files(&blossom.url, None);
    ben.enable_files(&blossom.url, None);
    anna.start().await;
    ben.start().await;

    let opened = Arc::new(Mutex::new(0_u32));
    let counted = Arc::clone(&opened);
    let source = Source::opened_by(move || {
        let mut times = counted.lock().expect("count");
        *times += 1;
        let mut bytes = PLAN.to_vec();
        // The second look at the file finds another byte.
        if *times > 1 {
            bytes[5] ^= 1;
        }
        Ok(Box::new(std::io::Cursor::new(bytes)) as Box<dyn Read + Send>)
    });
    let file = Picked {
        name: "Plan.pdf".into(),
        mime: "application/pdf".into(),
        source,
        inline: false,
    };
    let error = send_picked(&anna, &ben, "", file)
        .await
        .expect_err("a changed file is not sent");
    assert!(error.to_string().contains("chat.file.changed"), "{error}");
    assert!(anna.messages_with(&ben).is_empty(), "no message was queued");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_that_grows_after_it_was_measured_stops_the_copy_and_takes_the_blob_down() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[url]).await;
    anna.enable_files(&blossom.url, None);
    ben.enable_files(&blossom.url, None);
    anna.start().await;
    ben.start().await;

    let opened = Arc::new(Mutex::new(0_u32));
    let counted = Arc::clone(&opened);
    let source = Source::opened_by(move || {
        let mut times = counted.lock().expect("count");
        *times += 1;
        let mut bytes = PLAN.to_vec();
        // The measuring pass and the upload see the file as it was; the copy finds more.
        if *times > 2 {
            bytes.extend_from_slice(b" and more that was appended meanwhile");
        }
        Ok(Box::new(std::io::Cursor::new(bytes)) as Box<dyn Read + Send>)
    });
    let file = Picked {
        name: "Plan.pdf".into(),
        mime: "application/pdf".into(),
        source,
        inline: false,
    };
    let error = send_picked(&anna, &ben, "", file)
        .await
        .expect_err("a file that grew is not sent");
    assert!(error.to_string().contains("chat.file.changed"), "{error}");
    assert!(anna.messages_with(&ben).is_empty(), "no message was queued");

    let uploaded = blossom
        .log()
        .into_iter()
        .find(|logged| logged.method == "PUT")
        .map(|put| hex(&Sha256::digest(&put.body)))
        .expect("the blob was uploaded first");
    assert!(
        !blossom.has(&uploaded),
        "the blob of a message that was never queued is deleted"
    );
}
