//! A joiner that goes through the link handshake and then disappears, for the host's cut tests.

use tokio::io::{duplex, split};
use tokio_util::sync::CancellationToken;

use super::tests::Newcomer;
use super::*;
use crate::sync::handshake::local_schema;
use crate::sync::test_support::Member;

/// A joiner that speaks the protocol correctly up to the transfer and then
/// disappears, as a crash or a cut connection would.
pub(super) async fn joiner_that_vanishes(
    main: &Member,
    joiner: &Newcomer,
    code: &LinkCode,
) -> (Result<Outcome, LinkError>, [u8; 32]) {
    joiner_that_vanishes_with(main, joiner, code, &CancellationToken::new()).await
}

/// As [`joiner_that_vanishes`], with the token the host is told to stop by. The link id is all
/// zeroes when the host stopped before it named one.
pub(super) async fn joiner_that_vanishes_with(
    main: &Member,
    joiner: &Newcomer,
    code: &LinkCode,
    cancel: &CancellationToken,
) -> (Result<Outcome, LinkError>, [u8; 32]) {
    use crate::sync::link::code::{Role as CodeRole, Transcript};
    let (host_side, join_side) = duplex(1 << 22);
    let (mut host_recv, mut host_send) = split(host_side);
    let (mut join_recv, mut join_send) = split(join_side);
    let host = Host {
        replica: &main.device.replica,
        keys: &main.keys,
        vault: main.vault,
        code,
        schema: local_schema(),
        now_ms: 1_000,
    };
    let script = async {
        let LinkMessage::Hello {
            nonce_h,
            endpoint_h,
            device_h,
        } = expect_value(&mut join_recv, HANDSHAKE_FRAME_LIMIT)
            .await
            .expect("hello")
        else {
            panic!("hello");
        };
        let nonce_n = [7u8; 32];
        let transcript = Transcript {
            nonce_h,
            nonce_n,
            endpoint_h,
            endpoint_n: joiner.keys.endpoint_id,
            device_h,
            device_n: joiner.keys.device_pubkey,
        };
        let proof = LinkMessage::Proof {
            nonce_n,
            endpoint_n: joiner.keys.endpoint_id,
            device_n: joiner.keys.device_pubkey,
            vault_device_uuid: joiner.device.db().device_id(),
            name: "vanishing".into(),
            schema: local_schema(),
            mac_n: code.proof(CodeRole::Joiner, &transcript),
        };
        write_value(&mut join_send, &proof, HANDSHAKE_FRAME_LIMIT)
            .await
            .expect("proof");
        expect_value::<_, LinkMessage>(&mut join_recv, HANDSHAKE_FRAME_LIMIT)
            .await
            .expect("host proof");
        // The main device waits for what the new device stored after every page (spec 106
        // FR-019), so a joiner that only reads would leave it waiting: it says what it "stored".
        let mut stored = 0;
        let link_id = loop {
            let Ok(frame) = expect_value::<_, LinkMessage>(&mut join_recv, FRAME_LIMIT).await
            else {
                break [0; 32];
            };
            match frame {
                LinkMessage::Transfer { link_id, .. } => break link_id,
                LinkMessage::Page(page) => {
                    stored += page.size();
                    write_value(
                        &mut join_send,
                        &LinkMessage::Applied {
                            done: stored,
                            page_done: true,
                        },
                        FRAME_LIMIT,
                    )
                    .await
                    .expect("applied");
                }
                _ => continue,
            }
        };
        // Dropping both halves ends the stream without a `Done`.
        drop(join_send);
        drop(join_recv);
        link_id
    };
    let mut timings = LinkTimings::default();
    // The host side ends with the run, as the connection does, so a joiner still waiting for a
    // frame sees the stream end.
    let host_run = async {
        let result = run(
            &mut host_send,
            &mut host_recv,
            joiner.keys.endpoint_id,
            &host,
            |_| {},
            async { Decision::Accept { as_main: false } },
            |_, _| {},
            &mut timings,
            cancel,
        )
        .await;
        drop(host_send);
        drop(host_recv);
        result
    };
    let (host_result, link_id) = tokio::join!(host_run, script);
    (host_result, link_id)
}
