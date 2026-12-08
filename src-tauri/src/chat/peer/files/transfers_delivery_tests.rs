//! How a file reaches an open or closed receiver and the receiver's second device.

use super::*;
use crate::storage::query::Query;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_reaches_an_open_receiver_and_both_keep_a_copy() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[url]).await;
    let reports = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&reports);
    anna.enable_files(&blossom.url, None);
    ben.enable_files(
        &blossom.url,
        Some(Arc::new(move |progress: Progress| {
            heard.lock().expect("reports").push(progress)
        })),
    );
    anna.start().await;
    ben.start().await;

    send_file(&anna, &ben, "Hier der Plan", PLAN)
        .await
        .expect("send");
    let at_anna = anna.messages_with(&ben);
    assert_eq!(at_anna[0].text.as_deref(), Some("Hier der Plan"));
    assert_eq!(at_anna[0].attachments[0].name.as_deref(), Some("Plan.pdf"));
    assert_eq!(file_state(&at_anna).as_deref(), Some("stored"));
    let id = attachment_id(&at_anna);
    assert_eq!(stored(&anna, &id).await.as_deref(), Some(PLAN));

    let at_ben = ben
        .wait_for(&anna, "the file at Ben", |m| {
            file_state(m).as_deref() == Some("stored")
        })
        .await;
    assert_eq!(attachment_id(&at_ben), id, "both name the same attachment");
    assert_eq!(at_ben[0].attachments[0].size, PLAN.len() as i64);
    assert_eq!(stored(&ben, &id).await.as_deref(), Some(PLAN));
    // The row is committed before the report goes out, so wait for the report too.
    let states_now = || -> Vec<String> {
        reports
            .lock()
            .expect("reports")
            .iter()
            .map(|p| p.state.clone())
            .collect()
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    while states_now().last().map(String::as_str) != Some("stored")
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let states = states_now();
    assert_eq!(
        states.last().map(String::as_str),
        Some("stored"),
        "{states:?}"
    );

    let on_server: Vec<u8> = blossom.log().into_iter().flat_map(|l| l.body).collect();
    assert!(
        !on_server.windows(PLAN.len()).any(|w| w == PLAN),
        "the server only saw ciphertext"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_closed_receiver_gets_the_file_when_it_opens_while_the_sender_is_gone() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(&[url]).await;
    anna.enable_files(&blossom.url, None);
    ben.enable_files(&blossom.url, None);
    // Ben's device was online once, so its chat key record is on the relay (spec 095).
    ben.start().await;
    ben.stop();
    anna.start().await;
    send_file(&anna, &ben, "", PLAN).await.expect("send");
    anna.wait_for(&ben, "sent", |m| {
        m.first()
            .and_then(|m| m.delivery)
            .is_some_and(|d| d != crate::chat::peer::messages::DeliveryState::Waiting)
    })
    .await;
    anna.stop();

    ben.start().await;
    let at_ben = ben
        .wait_for(&anna, "the file", |m| {
            file_state(m).as_deref() == Some("stored")
        })
        .await;
    assert_eq!(at_ben[0].text.as_deref(), Some(""), "a file without text");
    assert_eq!(
        stored(&ben, &attachment_id(&at_ben)).await.as_deref(),
        Some(PLAN)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_receivers_second_device_downloads_the_file_itself() {
    let (_relay, url) = mock_relay().await;
    let blossom = BlossomTestServer::start().await;
    let (anna, ben) = two_vaults(std::slice::from_ref(&url)).await;
    let ben_phone = ben.link();
    anna.learn(&ben).await;
    anna.enable_files(&blossom.url, None);
    ben.enable_files(&blossom.url, None);
    ben_phone.enable_files(&blossom.url, None);
    anna.start().await;
    ben.start().await;
    ben_phone.start().await;

    send_file(&anna, &ben, "für beide", PLAN)
        .await
        .expect("send");
    for device in [&ben, &ben_phone] {
        let found = device
            .wait_for(&anna, "the file on each of Ben's devices", |m| {
                file_state(m).as_deref() == Some("stored")
            })
            .await;
        assert_eq!(
            stored(device, &attachment_id(&found)).await.as_deref(),
            Some(PLAN)
        );
    }
    let pending = anna
        .db
        .read_blocking(|r| {
            r.query_row(
                "SELECT pending_devices FROM chat_blobs_no_sync",
                params![],
                |row| row.get::<_, String>(0),
            )
        })
        .expect("blob")
        .expect("one blob");
    let devices: Vec<String> = serde_json::from_str(&pending).expect("json");
    assert_eq!(devices.len(), 2, "both of Ben's devices: {devices:?}");
}
