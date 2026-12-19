use super::tests::{handshake, run};
use super::*;
use crate::sync::test_support::Member;

#[tokio::test]
async fn a_signature_for_another_endpoint_is_refused() {
    let main = Member::genesis();
    let linked = Member::join(&main);
    main.add(&linked);

    // The connection claims to come from an endpoint the dialer did not sign for.
    let (at_main, _) = run(&main, &linked, main.local(), linked.local(), [9; 32]).await;

    assert!(matches!(
        at_main,
        Err(HandshakeError::Refused(RejectCode::BadSignature))
    ));
}

#[tokio::test]
async fn a_device_of_another_vault_is_refused() {
    let main = Member::genesis();
    let foreign = Member::genesis();

    let (at_main, at_foreign) = handshake(&main, &foreign).await;

    assert!(matches!(
        at_main,
        Err(HandshakeError::Refused(RejectCode::ForeignVault))
    ));
    assert!(matches!(
        at_foreign,
        Err(HandshakeError::RefusedByPeer(RejectCode::ForeignVault))
    ));
}

#[tokio::test]
async fn another_schema_version_is_refused() {
    let main = Member::genesis();
    let linked = Member::join(&main);
    main.add(&linked);
    let mut newer = linked.local();
    newer.schema.haex_migration += 1;

    let (at_main, at_linked) =
        run(&main, &linked, main.local(), newer, linked.keys.endpoint_id).await;

    assert!(
        matches!(
            at_main,
            Err(HandshakeError::Halted {
                problem: Problem::IncompatibleVersion,
                device,
            }) if device == linked.keys.device_pubkey
        ),
        "{at_main:?}"
    );
    assert!(matches!(
        at_linked,
        Err(HandshakeError::RefusedByPeer(RejectCode::Incompatible))
    ));
}

/// Any fresh key pair that knows the vault's public identity proves its key. With another schema
/// it is refused as incompatible, but only a device the list names is halted: a halt leaves a
/// stored problem behind, which a stranger must not be able to cause.
#[tokio::test]
async fn an_unlisted_key_of_another_schema_version_is_refused_without_a_halt() {
    let main = Member::genesis();
    let stranger = Member::join(&main);
    let mut newer = stranger.local();
    newer.schema.haex_migration += 1;

    let (at_main, at_stranger) = run(
        &main,
        &stranger,
        main.local(),
        newer,
        stranger.keys.endpoint_id,
    )
    .await;

    assert!(
        matches!(
            at_main,
            Err(HandshakeError::Refused(RejectCode::Incompatible))
        ),
        "{at_main:?}"
    );
    assert!(matches!(
        at_stranger,
        Err(HandshakeError::RefusedByPeer(RejectCode::Incompatible))
    ));
}

/// The dialing side: an accepting key the list does not name answers `Accept` with another
/// schema. The dialer refuses it without halting that key.
#[tokio::test]
async fn an_unlisted_acceptor_of_another_schema_version_is_refused_without_a_halt() {
    use crate::sync::wire::{expect_frame, Signature};
    use tokio::io::{duplex, split};

    let main = Member::genesis();
    let linked = Member::join(&main);
    main.add(&linked);
    linked.device.pull_from(&main.device);
    let stranger = Member::join(&main);
    let noop = |_tables: std::collections::BTreeSet<String>| {};
    let no_schema = |_schema: SchemaVersion| {};
    let (a_side, d_side) = duplex(1 << 20);
    let (mut a_recv, mut a_send) = split(a_side);
    let (mut d_recv, mut d_send) = split(d_side);

    let mut schema = local_schema();
    schema.haex_migration += 1;
    let list = effective_ref(
        &load_lists(&main.device.replica, main.vault)
            .await
            .expect("lists"),
    )
    .expect("a list");
    let nonce_a = [7u8; 32];
    let accepting = async {
        let challenge = Message::Challenge {
            v: PROTOCOL_VERSION,
            nonce_a,
            endpoint_a: stranger.keys.endpoint_id,
            list,
            schema: local_schema(),
        };
        write_frame(&mut a_send, &challenge, HANDSHAKE_FRAME_LIMIT)
            .await
            .expect("challenge");
        let nonce_d = loop {
            match expect_frame(&mut a_recv, HANDSHAKE_FRAME_LIMIT)
                .await
                .expect("read")
            {
                Message::Response { nonce_d, .. } => break nonce_d,
                Message::DeviceListPush { .. } => continue,
                other => panic!("expected a Response, got {other:?}"),
            }
        };
        let signed = transcript(
            &nonce_a,
            &nonce_d,
            &stranger.keys.endpoint_id,
            &linked.keys.endpoint_id,
            &main.vault,
        );
        let accept = Message::Accept {
            device_a: stranger.keys.device_pubkey,
            schema,
            list,
            sig_a: Signature(sign(&stranger.local(), &signed).expect("sign")),
        };
        write_frame(&mut a_send, &accept, HANDSHAKE_FRAME_LIMIT)
            .await
            .expect("accept");
    };
    let linked_local = linked.local();
    let dialing = dial_with(
        &mut d_send,
        &mut d_recv,
        &linked.device.replica,
        &linked_local,
        stranger.keys.endpoint_id,
        &noop,
        &no_schema,
    );
    let ((), at_linked) = tokio::join!(accepting, dialing);

    assert!(
        matches!(
            at_linked,
            Err(HandshakeError::Refused(RejectCode::Incompatible))
        ),
        "{at_linked:?}"
    );
}

#[tokio::test]
async fn the_schema_is_only_judged_after_the_peer_proved_its_key() {
    let main = Member::genesis();
    let linked = Member::join(&main);
    main.add(&linked);
    let mut newer = linked.local();
    newer.schema.crdt_trigger += 1;

    // The connection claims to come from an endpoint the dialer did not
    // sign for: nobody proved anything, so no device gets a problem.
    let (at_main, _) = run(&main, &linked, main.local(), newer, [9; 32]).await;

    assert!(matches!(
        at_main,
        Err(HandshakeError::Refused(RejectCode::BadSignature))
    ));
}

#[tokio::test]
async fn a_listed_key_speaking_from_another_endpoint_is_a_duplicate() {
    let main = Member::genesis();
    let linked = Member::join(&main);
    main.add(&linked);
    // A copy of the linked installation: same device key, other endpoint.
    let mut copy_keys = linked.keys.clone();
    copy_keys.endpoint_id = [5; 32];
    let copy = Local {
        keys: &copy_keys,
        vault: linked.vault,
        schema: local_schema(),
    };

    let (at_main, at_copy) = run(&main, &linked, main.local(), copy, [5; 32]).await;

    assert!(
        matches!(
            at_main,
            Err(HandshakeError::Halted {
                problem: Problem::Duplicate,
                device,
            }) if device == linked.keys.device_pubkey
        ),
        "{at_main:?}"
    );
    assert!(matches!(
        at_copy,
        Err(HandshakeError::RefusedByPeer(RejectCode::Duplicate))
    ));
}

#[tokio::test]
async fn a_copy_of_the_accepting_device_is_a_duplicate() {
    let main = Member::genesis();
    let linked = Member::join(&main);
    main.add(&linked);
    linked.device.pull_from(&main.device);
    // Dials with main's own device key from another endpoint.
    let mut copy_keys = main.keys.clone();
    copy_keys.endpoint_id = [6; 32];
    let copy = Local {
        keys: &copy_keys,
        vault: main.vault,
        schema: local_schema(),
    };

    let (at_main, _) = run(&main, &linked, main.local(), copy, [6; 32]).await;

    assert!(
        matches!(
            at_main,
            Err(HandshakeError::Halted {
                problem: Problem::Duplicate,
                device,
            }) if device == main.keys.device_pubkey
        ),
        "{at_main:?}"
    );
}

#[test]
fn the_schema_names_this_builds_migrations_and_triggers() {
    let schema = local_schema();
    assert_eq!(schema.protocol, u32::from(PROTOCOL_VERSION));
    assert!(schema.haex_migration >= 21);
    assert_eq!(schema.crdt_trigger, HAEX_TRIGGER_VERSION as u32);
}
