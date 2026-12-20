//! The dialing side of the handshake.

use super::{
    admit, effective_ref, halted, load_lists, notify_applied, push_if_better, read_pushes_until,
    sign, store_pushed, transcript, HandshakeError, Local, Peer,
};
use crate::sync::keys::{self};
use crate::sync::replica::Replica;
use crate::sync::signing::{self, Domain};
use crate::sync::wire::{
    expect_challenge, write_frame, ChallengeError, Message, RejectCode, SchemaVersion, Signature,
    HANDSHAKE_FRAME_LIMIT, PROTOCOL_VERSION,
};
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};

/// The dialing side.
pub async fn dial<W, R>(
    send: &mut W,
    recv: &mut R,
    replica: &Arc<Replica>,
    local: &Local<'_>,
    remote_endpoint: [u8; 32],
) -> Result<Peer, HandshakeError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncRead + Unpin + Send,
{
    let noop = |_tables: BTreeSet<String>| {};
    let no_schema = |_schema: SchemaVersion| {};
    dial_with(
        send,
        recv,
        replica,
        local,
        remote_endpoint,
        &noop,
        &no_schema,
    )
    .await
}

/// The dialing side with a callback for device lists learned in the handshake and one for the
/// accepting side's version state, called as soon as its `Challenge` is read. The dialer still
/// answers with its `Response` when the states differ, so the accepting side learns its state too.
pub(crate) async fn dial_with<W, R>(
    send: &mut W,
    recv: &mut R,
    replica: &Arc<Replica>,
    local: &Local<'_>,
    remote_endpoint: [u8; 32],
    on_applied: &(dyn Fn(BTreeSet<String>) + Send + Sync),
    on_schema: &(dyn Fn(SchemaVersion) + Send + Sync),
) -> Result<Peer, HandshakeError>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncRead + Unpin + Send,
{
    let challenge = match expect_challenge(recv, HANDSHAKE_FRAME_LIMIT).await {
        Ok(message) => message,
        // Another protocol version: its `Challenge` may not decode, and its state stays unknown.
        Err(ChallengeError::Version(_)) => {
            return Err(HandshakeError::Refused(RejectCode::Incompatible))
        }
        Err(ChallengeError::Wire(error)) => return Err(error.into()),
    };
    let Message::Challenge {
        v,
        nonce_a,
        endpoint_a,
        list: their_list,
        schema: their_schema,
    } = challenge
    else {
        return Err(HandshakeError::Protocol("expected a Challenge"));
    };
    if v != PROTOCOL_VERSION {
        return Err(HandshakeError::Refused(RejectCode::Incompatible));
    }
    if endpoint_a != remote_endpoint {
        return Err(HandshakeError::Refused(RejectCode::BadSignature));
    }
    on_schema(their_schema);

    let lists = load_lists(replica, local.vault).await?;
    let own = effective_ref(&lists)?;
    push_if_better(send, &lists, &own, &their_list).await?;
    let nonce_d = *keys::random_bytes::<32>();
    let own_transcript = transcript(
        &nonce_a,
        &nonce_d,
        &local.keys.endpoint_id,
        &remote_endpoint,
        &local.vault,
    );
    let response = Message::Response {
        v: PROTOCOL_VERSION,
        device_d: local.keys.device_pubkey,
        vault: local.vault,
        nonce_d,
        schema: local.schema,
        list: own,
        sig_d: Signature(sign(local, &own_transcript)?),
    };
    write_frame(send, &response, HANDSHAKE_FRAME_LIMIT).await?;

    let (pushed, answer) = read_pushes_until(recv, |m| {
        matches!(m, Message::Accept { .. } | Message::Reject { .. })
    })
    .await?;
    let (device_a, schema, sig_a) = match answer {
        Message::Accept {
            device_a,
            schema,
            sig_a,
            ..
        } => (device_a, schema, sig_a),
        Message::Reject { code } => {
            // What the peer pushed before refusing is still true: a list is signed by the vault
            // identity and checked on its own. It is how a removed device hears that it was
            // removed (FR-034), so it is kept although the peer refuses this device.
            if !pushed.is_empty() {
                match store_pushed(replica, local.vault, pushed, lists).await {
                    Ok((_, changed)) => notify_applied(on_applied, changed),
                    Err(error) => {
                        log::debug!("sync: a list pushed before a refusal was not stored: {error}")
                    }
                }
            }
            return Err(HandshakeError::RefusedByPeer(code));
        }
        _ => return Err(HandshakeError::Protocol("expected Accept or Reject")),
    };
    let their_transcript = transcript(
        &nonce_a,
        &nonce_d,
        &remote_endpoint,
        &local.keys.endpoint_id,
        &local.vault,
    );
    if signing::verify(Domain::DeviceAuth, &their_transcript, &sig_a.0, &device_a).is_err() {
        return Err(HandshakeError::Refused(RejectCode::BadSignature));
    }
    if schema != local.schema {
        return Err(halted(RejectCode::Incompatible, device_a, &lists));
    }
    let (lists, changed) = store_pushed(replica, local.vault, pushed, lists).await?;
    notify_applied(on_applied, changed);
    admit(&lists, &device_a, &remote_endpoint, local).map_err(|code| halted(code, device_a, &lists))
}
