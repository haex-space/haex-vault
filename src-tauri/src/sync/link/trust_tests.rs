use tokio::io::duplex;

use super::*;
use crate::sync::column_signer::Signer;
use crate::sync::test_support::{Device, Member};

const PIPE: usize = 1 << 20;

/// Runs [`receive_trust`] on `joiner` with `message` as the main device's message; returns its
/// result and what the new device sent back.
async fn receive(joiner: &Device, message: &LinkMessage) -> (Result<Trusted, LinkError>, Vec<u8>) {
    let (mut host, mut from_host) = duplex(PIPE);
    write_value(&mut host, message, FRAME_LIMIT)
        .await
        .expect("send the message");
    let (mut to_host, mut back) = duplex(PIPE);
    let result = receive_trust(&mut to_host, &mut from_host, &joiner.replica).await;
    drop(to_host);
    let mut sent = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut back, &mut sent)
        .await
        .expect("read what was sent");
    (result, sent)
}

#[tokio::test]
async fn the_new_device_trusts_the_listed_devices_and_learns_the_vault_key() {
    let main = Member::genesis();
    let joiner = Device::new();
    let message = trust_message(&main.device.replica)
        .await
        .expect("trust message");
    let LinkMessage::Trust { lists, .. } = &message else {
        panic!("a trust message");
    };
    assert!(!lists.is_empty(), "the main device sends its lists");

    let (result, sent) = receive(&joiner, &message).await;
    assert_eq!(result.expect("trusted").vault, main.vault);
    assert!(sent.is_empty(), "nothing goes back on success");
    let signers = DeviceSigner::of(joiner.db())
        .expect("registry lock")
        .expect("provider")
        .signers();
    assert_eq!(
        signers.get(&main.keys.device_pubkey),
        Some(&Signer::Trusted)
    );
}

#[tokio::test]
async fn the_new_device_assembles_chunked_trust_history() {
    let main = Member::genesis();
    let joiner = Device::new();
    let LinkMessage::Trust {
        vault_pubkey,
        lists,
    } = trust_message(&main.device.replica)
        .await
        .expect("trust message")
    else {
        panic!("a trust message");
    };
    let lists = vec![lists[0].clone(); 512];
    let archive = postcard::to_stdvec(&lists).expect("encode device lists");
    assert!(archive.len() > TRUST_CHUNK_SIZE);

    let (mut host, mut from_host) = duplex(PIPE);
    for (index, bytes) in archive.chunks(TRUST_CHUNK_SIZE).enumerate() {
        write_value(
            &mut host,
            &LinkMessage::TrustChunk {
                vault_pubkey,
                bytes: bytes.to_vec(),
                complete: (index + 1) * TRUST_CHUNK_SIZE >= archive.len(),
            },
            FRAME_LIMIT,
        )
        .await
        .expect("send trust chunk");
    }
    let (mut to_host, mut back) = duplex(PIPE);
    let result = receive_trust(&mut to_host, &mut from_host, &joiner.replica).await;
    drop(to_host);
    let mut sent = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut back, &mut sent)
        .await
        .expect("read what was sent");

    let trusted = result.expect("trusted history");
    assert_eq!(trusted.vault, vault_pubkey);
    assert!(
        !trusted.lists.is_empty(),
        "the lists come back, for the end of the link"
    );
    assert!(sent.is_empty(), "nothing goes back on success");
}

#[tokio::test]
async fn a_short_nonfinal_trust_chunk_is_rejected() {
    let joiner = Device::new();
    let message = LinkMessage::TrustChunk {
        vault_pubkey: [0; 32],
        bytes: vec![1, 2, 3],
        complete: false,
    };

    let (result, _) = receive(&joiner, &message).await;

    assert!(matches!(result, Err(LinkError::Protocol(_))), "{result:?}");
}

#[tokio::test]
async fn lists_another_vault_key_signed_end_the_link_as_incompatible() {
    let main = Member::genesis();
    let other = Member::genesis();
    let joiner = Device::new();
    let LinkMessage::Trust { lists, .. } = trust_message(&main.device.replica)
        .await
        .expect("trust message")
    else {
        panic!("a trust message");
    };
    let forged = LinkMessage::Trust {
        vault_pubkey: other.vault,
        lists,
    };
    let before = DeviceSigner::of(joiner.db())
        .expect("registry lock")
        .expect("provider")
        .signers();

    let (result, sent) = receive(&joiner, &forged).await;
    assert!(matches!(result, Err(LinkError::List(_))), "{result:?}");
    let abort = read_message(&mut sent.as_slice(), FRAME_LIMIT)
        .await
        .expect("an abort");
    assert_eq!(
        abort,
        LinkMessage::Abort {
            reason: AbortReason::Incompatible
        }
    );
    let after = DeviceSigner::of(joiner.db())
        .expect("registry lock")
        .expect("provider")
        .signers();
    assert_eq!(after, before, "nothing is trusted");
}

#[tokio::test]
async fn an_abort_or_another_message_instead_of_the_lists_ends_the_link() {
    let joiner = Device::new();
    let abort = LinkMessage::Abort {
        reason: AbortReason::Cancelled,
    };
    let (result, _) = receive(&joiner, &abort).await;
    assert!(
        matches!(result, Err(LinkError::Aborted(AbortReason::Cancelled))),
        "{result:?}"
    );

    let other = LinkMessage::ResumeAccept {
        nonce_h: [0; 32],
        total_remaining: 0,
        schema: crate::sync::handshake::local_schema(),
        mac_h: [0; 32],
    };
    let (result, _) = receive(&joiner, &other).await;
    assert!(matches!(result, Err(LinkError::Protocol(_))), "{result:?}");
}

#[tokio::test]
async fn a_trust_history_beyond_the_total_limit_is_rejected_while_it_arrives() {
    const LIMIT: usize = 16 * TRUST_CHUNK_SIZE;
    let (mut host, mut from_host) = duplex(4 * LIMIT);
    // One chunk more than the limit allows, every one of them well formed.
    for _ in 0..=LIMIT / TRUST_CHUNK_SIZE {
        write_value(
            &mut host,
            &LinkMessage::TrustChunk {
                vault_pubkey: [0; 32],
                bytes: vec![0; TRUST_CHUNK_SIZE],
                complete: false,
            },
            FRAME_LIMIT,
        )
        .await
        .expect("send trust chunk");
    }

    let result = read_trust(&mut from_host, LIMIT).await;

    assert!(
        matches!(
            result,
            Err(LinkError::Protocol("device-list history too large"))
        ),
        "{result:?}"
    );
}
