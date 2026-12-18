use super::*;

fn round_trip(message: &LinkMessage) -> LinkMessage {
    let bytes = postcard::to_allocvec(message).expect("encode");
    postcard::from_bytes(&bytes).expect("decode")
}

#[test]
fn the_plan_and_an_acknowledgement_survive_a_round_trip() {
    let plan = LinkMessage::Plan {
        total: 480_000_000,
        link_id: [7; 32],
    };
    assert_eq!(round_trip(&plan), plan);
    let applied = LinkMessage::Applied {
        done: 4_194_304,
        page_done: true,
    };
    assert_eq!(round_trip(&applied), applied);
    let receipt = LinkMessage::AppliedAck { done: 4_194_304 };
    assert_eq!(round_trip(&receipt), receipt);
}

/// The two messages are told apart on the wire, and a frame of one is no frame of the other.
#[test]
fn an_acknowledgement_does_not_read_as_a_plan() {
    let applied = postcard::to_allocvec(&LinkMessage::Applied {
        done: 1,
        page_done: true,
    })
    .expect("encode");
    assert!(!matches!(
        postcard::from_bytes::<LinkMessage>(&applied),
        Ok(LinkMessage::Plan { .. })
    ));
    let plan = postcard::to_allocvec(&LinkMessage::Plan {
        total: 1,
        link_id: [0; 32],
    })
    .expect("encode");
    assert!(!matches!(
        postcard::from_bytes::<LinkMessage>(&plan),
        Ok(LinkMessage::Applied { .. })
    ));
}

// --- Continuing a paused link (spec 106, contracts/wire.md `haex-link-resume/2`) ---

#[test]
fn the_continue_messages_survive_a_round_trip() {
    let hello = LinkMessage::ResumeHello {
        link_id: [1; 32],
        nonce_n: [2; 32],
        vector: [(Uuid::from_bytes([3; 16]), "hlc-1".to_string())].into(),
        schema: crate::sync::handshake::local_schema(),
        mac_n: [4; 32],
    };
    assert_eq!(round_trip(&hello), hello);
    let accept = LinkMessage::ResumeAccept {
        nonce_h: [5; 32],
        total_remaining: 123_456,
        schema: crate::sync::handshake::local_schema(),
        mac_h: [6; 32],
    };
    assert_eq!(round_trip(&accept), accept);
}

/// Messages from before the continue variants still decode: a pinned byte string of `Plan` and of
/// `Abort` (variant tag, then the fields) as the stage that introduced them wrote it.
#[test]
fn the_variants_before_the_continue_ones_keep_their_indices() {
    let mut plan = vec![9u8, 1];
    plan.extend([0u8; 32]);
    assert_eq!(
        postcard::from_bytes::<LinkMessage>(&plan).expect("a Plan of before"),
        LinkMessage::Plan {
            total: 1,
            link_id: [0; 32]
        }
    );
    assert_eq!(
        postcard::from_bytes::<LinkMessage>(&[8, 2]).expect("an Abort of before"),
        LinkMessage::Abort {
            reason: AbortReason::Cancelled
        }
    );
    assert_eq!(
        postcard::to_allocvec(&LinkMessage::Applied {
            done: 0,
            page_done: false
        })
        .expect("encode")[0],
        10
    );
    assert_eq!(
        postcard::to_allocvec(&LinkMessage::AppliedAck { done: 0 }).expect("encode")[0],
        11
    );
}

#[test]
fn the_continue_variants_are_appended_at_the_end() {
    let hello = postcard::to_allocvec(&LinkMessage::ResumeHello {
        link_id: [0; 32],
        nonce_n: [0; 32],
        vector: Vector::new(),
        schema: crate::sync::handshake::local_schema(),
        mac_n: [0; 32],
    })
    .expect("encode");
    let accept = postcard::to_allocvec(&LinkMessage::ResumeAccept {
        nonce_h: [0; 32],
        total_remaining: 0,
        schema: crate::sync::handshake::local_schema(),
        mac_h: [0; 32],
    })
    .expect("encode");

    assert_eq!((hello[0], accept[0]), (12, 13));
}

#[tokio::test]
async fn a_hello_over_the_handshake_limit_is_rejected() {
    use crate::sync::wire::{write_value, HANDSHAKE_FRAME_LIMIT};
    // An origin is 16 bytes and its position a short string: some thousands exceed 64 KiB.
    let vector: Vector = (0..4_000u32)
        .map(|n| {
            let mut bytes = [0u8; 16];
            bytes[..4].copy_from_slice(&n.to_be_bytes());
            (
                Uuid::from_bytes(bytes),
                "0000000000000000-0000-node".to_string(),
            )
        })
        .collect();
    let hello = LinkMessage::ResumeHello {
        link_id: [1; 32],
        nonce_n: [2; 32],
        vector,
        schema: crate::sync::handshake::local_schema(),
        mac_n: [4; 32],
    };
    let mut sink = Vec::new();

    let result = write_value(&mut sink, &hello, HANDSHAKE_FRAME_LIMIT).await;

    assert!(result.is_err(), "a frame over 64 KiB is not written");
    assert!(sink.is_empty(), "and nothing of it went out");
}

#[tokio::test]
async fn a_hello_frame_over_the_handshake_limit_is_refused_before_its_body_is_read() {
    use crate::sync::wire::{expect_value, HANDSHAKE_FRAME_LIMIT};
    // The announced length alone is over the limit; the body never follows.
    let announced = (HANDSHAKE_FRAME_LIMIT as u32 + 1).to_be_bytes();
    let mut reader: &[u8] = &announced;

    let result = expect_value::<_, LinkMessage>(&mut reader, HANDSHAKE_FRAME_LIMIT).await;

    assert!(result.is_err());
}

#[tokio::test(start_paused = true)]
async fn a_read_that_sees_nothing_for_twenty_seconds_times_out() {
    use crate::sync::link::error::LinkError;
    use crate::sync::wire::FRAME_LIMIT;
    let (mut quiet, _other_end) = tokio::io::duplex(64);

    let result = read_message(&mut quiet, FRAME_LIMIT).await;

    assert!(matches!(result, Err(LinkError::TimedOut)), "{result:?}");
}

#[tokio::test(start_paused = true)]
async fn a_message_that_arrives_in_time_is_read() {
    use crate::sync::wire::{write_value, FRAME_LIMIT};
    let (mut reader, mut writer) = tokio::io::duplex(1024);
    write_value(
        &mut writer,
        &LinkMessage::AppliedAck { done: 7 },
        FRAME_LIMIT,
    )
    .await
    .expect("write");

    let read = read_message(&mut reader, FRAME_LIMIT).await.expect("read");

    assert_eq!(read, LinkMessage::AppliedAck { done: 7 });
}
