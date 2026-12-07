use super::*;

#[tokio::test]
async fn a_peer_that_stops_reading_cannot_hold_the_reply_write_forever() {
    let (mut send, _recv) = tokio::io::duplex(1);
    let reply = Message::JoinReply {
        v: VERSION,
        status: JoinStatus::Closed,
    };
    let started = Instant::now();

    assert!(!tokio::time::timeout(
        Duration::from_secs(1),
        super::write_reply_with_limit(&mut send, &reply, Duration::from_millis(10)),
    )
    .await
    .expect("the bounded write returns"));
    assert!(started.elapsed() < Duration::from_secs(1));
}
