//! The main device refuses every continuation that does not check, the same way each time: the
//! connection closes and no message was sent (spec 106 research R8, contracts/wire.md).

use tokio::io::{duplex, split, AsyncWriteExt};

use super::resume_support::{break_link, resume_host, several_groups, Cut};
use super::tests::{pending_of, Newcomer};
use super::*;
use crate::sync::link::code::{resume_mac_new, vector_hash, ResumeHello};
use crate::sync::link::error::LinkError;
use crate::sync::link::path_log::LinkTimings;
use crate::sync::link::pending::MAX_AGE_MS;
use crate::sync::link::wire::LinkMessage;
use crate::sync::progress::Vector;
use crate::sync::test_support::Member;
use crate::sync::wire::{read_value, write_value, HANDSHAKE_FRAME_LIMIT};

/// A main device and a new device whose link broke before the first page.
struct Paused {
    main: Member,
    joiner: Newcomer,
    link_id: [u8; 32],
    secret: [u8; 32],
}

async fn paused() -> Paused {
    let (main, joiner) = several_groups();
    let code = LinkCode::generate();
    break_link(&main, &joiner, &code, Cut::BeforeTheFirstPage, 1_000).await;
    let record = pending_of(&main.device).remove(0);
    Paused {
        link_id: record.link_id,
        secret: *record.resume_secret,
        main,
        joiner,
    }
}

impl Paused {
    /// A hello as the new device would send it, from `endpoint`.
    fn hello(&self, endpoint: [u8; 32]) -> LinkMessage {
        let vector = Vector::new();
        let nonce_n = [5; 32];
        let mac_n = resume_mac_new(
            &self.secret,
            &ResumeHello {
                link_id: self.link_id,
                nonce_n,
                endpoint_n: endpoint,
                endpoint_h: self.main.keys.endpoint_id,
                vector_hash: vector_hash(&vector),
                schema: crate::sync::handshake::local_schema(),
            },
        );
        LinkMessage::ResumeHello {
            link_id: self.link_id,
            nonce_n,
            vector,
            schema: crate::sync::handshake::local_schema(),
            mac_n,
        }
    }
}

/// What the main device does with `first` (raw bytes of a frame) from `remote`, and whether
/// anything came back before it closed.
async fn answer(
    host: &crate::sync::link::resume_host::ResumeHost,
    remote: [u8; 32],
    frame: Vec<u8>,
    now_ms: u64,
) -> (
    Result<crate::sync::link::resume_host::Resumed, LinkError>,
    bool,
) {
    // Large enough for every page: nothing reads the replies while the main device runs.
    let (host_side, client_side) = duplex(1 << 26);
    let (mut host_recv, mut host_send) = split(host_side);
    let (mut client_recv, mut client_send) = split(client_side);
    client_send
        .write_all(&frame)
        .await
        .expect("write the hello");
    client_send.shutdown().await.expect("nothing more to say");
    let result = host
        .serve(
            &mut host_send,
            &mut host_recv,
            remote,
            now_ms,
            |_| {},
            &mut LinkTimings::default(),
        )
        .await;
    // The connection closes when the main device is done with it.
    drop((host_send, host_recv));
    let reply = read_value::<_, LinkMessage>(&mut client_recv, HANDSHAKE_FRAME_LIMIT)
        .await
        .ok()
        .flatten();
    (result, reply.is_some())
}

/// The bytes of a frame for `message`.
async fn frame(message: &LinkMessage) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_value(&mut bytes, message, HANDSHAKE_FRAME_LIMIT)
        .await
        .expect("encode");
    bytes
}

async fn assert_refused(
    host: &crate::sync::link::resume_host::ResumeHost,
    remote: [u8; 32],
    frame: Vec<u8>,
    now_ms: u64,
    what: &str,
) {
    let (result, replied) = answer(host, remote, frame, now_ms).await;
    assert!(
        matches!(result, Err(LinkError::Refused)),
        "{what}: {result:?}"
    );
    assert!(!replied, "{what}: the main device must not answer");
}

#[tokio::test]
async fn an_unknown_link_is_refused_without_an_answer() {
    let p = paused().await;
    let host = resume_host(&p.main);
    let mut hello = p.hello(p.joiner.keys.endpoint_id);
    if let LinkMessage::ResumeHello { link_id, .. } = &mut hello {
        *link_id = [9; 32];
    }

    assert_refused(
        &host,
        p.joiner.keys.endpoint_id,
        frame(&hello).await,
        2_000,
        "unknown link id",
    )
    .await;
}

#[tokio::test]
async fn a_record_that_is_not_transferring_is_refused() {
    let p = paused().await;
    p.main
        .device
        .db()
        .write(|tx| pending::set_state(tx, &p.link_id, pending::State::AwaitingPublication))
        .expect("state");
    let host = resume_host(&p.main);

    assert_refused(
        &host,
        p.joiner.keys.endpoint_id,
        frame(&p.hello(p.joiner.keys.endpoint_id)).await,
        2_000,
        "awaiting publication",
    )
    .await;
}

#[tokio::test]
async fn a_record_older_than_the_retention_time_is_refused() {
    let p = paused().await;
    let host = resume_host(&p.main);
    let created = pending_of(&p.main.device)[0].created_at as u64;

    assert_refused(
        &host,
        p.joiner.keys.endpoint_id,
        frame(&p.hello(p.joiner.keys.endpoint_id)).await,
        created + MAX_AGE_MS as u64 + 1,
        "too old",
    )
    .await;
}

#[tokio::test]
async fn a_wrong_mac_is_refused() {
    let mut p = paused().await;
    p.secret = [0xEE; 32];
    let host = resume_host(&p.main);

    assert_refused(
        &host,
        p.joiner.keys.endpoint_id,
        frame(&p.hello(p.joiner.keys.endpoint_id)).await,
        2_000,
        "wrong secret",
    )
    .await;
}

#[tokio::test]
async fn another_endpoint_than_the_one_the_record_names_is_refused() {
    let p = paused().await;
    let host = resume_host(&p.main);
    let stranger = [0xAB; 32];

    // Valid under the secret for the stranger's endpoint, but the record names another.
    assert_refused(
        &host,
        stranger,
        frame(&p.hello(stranger)).await,
        2_000,
        "wrong endpoint",
    )
    .await;
}

#[tokio::test]
async fn a_malformed_vector_is_refused() {
    let p = paused().await;
    let host = resume_host(&p.main);
    // The variant tag of `ResumeHello`, its fixed fields, then a vector that cuts off.
    let mut body = vec![12u8];
    body.extend([1u8; 32]);
    body.extend([2u8; 32]);
    body.extend([0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
    let mut bytes = (body.len() as u32).to_be_bytes().to_vec();
    bytes.extend(body);

    assert_refused(
        &host,
        p.joiner.keys.endpoint_id,
        bytes,
        2_000,
        "malformed vector",
    )
    .await;
}

#[tokio::test]
async fn a_message_that_is_not_a_hello_is_refused() {
    let p = paused().await;
    let host = resume_host(&p.main);

    assert_refused(
        &host,
        p.joiner.keys.endpoint_id,
        frame(&LinkMessage::AppliedAck { done: 1 }).await,
        2_000,
        "another message",
    )
    .await;
}

#[tokio::test]
async fn a_second_continuation_of_a_link_that_runs_is_told_to_wait() {
    let p = paused().await;
    let host = resume_host(&p.main);
    // One is running for this link now.
    host.running.lock().expect("lock").insert(p.link_id);

    let (result, replied) = answer(
        &host,
        p.joiner.keys.endpoint_id,
        frame(&p.hello(p.joiner.keys.endpoint_id)).await,
        2_000,
    )
    .await;
    assert!(matches!(result, Err(LinkError::Busy)), "{result:?}");
    assert!(!replied);
    assert!(
        host.running.lock().expect("lock").contains(&p.link_id),
        "the running one is not disturbed"
    );
}

#[tokio::test]
async fn a_continuation_of_another_link_does_not_keep_this_one_out() {
    let p = paused().await;
    let host = resume_host(&p.main);
    host.running.lock().expect("lock").insert([9; 32]);

    let (result, replied) = answer(
        &host,
        p.joiner.keys.endpoint_id,
        frame(&p.hello(p.joiner.keys.endpoint_id)).await,
        2_000,
    )
    .await;

    assert!(replied, "{result:?}");
}

#[tokio::test]
async fn a_link_of_another_vault_is_unknown() {
    let p = paused().await;
    let other = Member::genesis();
    let host = resume_host(&other);

    assert_refused(
        &host,
        p.joiner.keys.endpoint_id,
        frame(&p.hello(p.joiner.keys.endpoint_id)).await,
        2_000,
        "a vault that never made the link",
    )
    .await;
}

#[tokio::test]
async fn a_finished_refusal_leaves_the_record_as_it_was() {
    let p = paused().await;
    let host = resume_host(&p.main);
    let before = pending_of(&p.main.device);

    let mut wrong = p.hello(p.joiner.keys.endpoint_id);
    if let LinkMessage::ResumeHello { mac_n, .. } = &mut wrong {
        mac_n[0] ^= 1;
    }
    assert_refused(
        &host,
        p.joiner.keys.endpoint_id,
        frame(&wrong).await,
        2_000,
        "a flipped bit",
    )
    .await;

    assert_eq!(pending_of(&p.main.device), before);
}
