//! The accepting side of the handshake.

use super::{
    admit, effective_ref, load_lists, notify_applied, push_if_better, read_pushes_until, refuse,
    sign, store_pushed, transcript, HandshakeError, Local, Peer,
};
use crate::sync::keys::{self};
use crate::sync::replica::Replica;
use crate::sync::signing::{self, Domain};
use crate::sync::wire::{
    write_frame, Message, RejectCode, SchemaVersion, Signature, HANDSHAKE_FRAME_LIMIT,
    PROTOCOL_VERSION,
};
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};

/// The accepting side.
pub async fn accept<W, R>(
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
    accept_with(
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

/// The accepting side with a callback for device lists learned in the handshake and one for the
/// dialing side's version state, called once the dialer proved its key and before the versions
/// are compared (spec 059 FR-005).
pub(crate) async fn accept_with<W, R>(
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
    let lists = load_lists(replica, local.vault).await?;
    let nonce_a = *keys::random_bytes::<32>();
    let challenge = Message::Challenge {
        v: PROTOCOL_VERSION,
        nonce_a,
        endpoint_a: local.keys.endpoint_id,
        list: effective_ref(&lists)?,
        schema: local.schema,
    };
    write_frame(send, &challenge, HANDSHAKE_FRAME_LIMIT).await?;

    let (pushed, response) =
        read_pushes_until(recv, |m| matches!(m, Message::Response { .. })).await?;
    let Message::Response {
        v,
        device_d,
        vault,
        nonce_d,
        schema,
        list: their_list,
        sig_d,
    } = response
    else {
        return Err(HandshakeError::Protocol("expected a Response"));
    };
    let their_transcript = transcript(
        &nonce_a,
        &nonce_d,
        &remote_endpoint,
        &local.keys.endpoint_id,
        &vault,
    );
    let checked = if vault != local.vault {
        Err(RejectCode::ForeignVault)
    } else if signing::verify(Domain::DeviceAuth, &their_transcript, &sig_d.0, &device_d).is_err() {
        Err(RejectCode::BadSignature)
    } else {
        on_schema(schema);
        if v != PROTOCOL_VERSION || schema != local.schema {
            Err(RejectCode::Incompatible)
        } else {
            Ok(())
        }
    };
    if let Err(code) = checked {
        return refuse(send, code, &device_d, &lists).await;
    }

    let (lists, changed) = store_pushed(replica, local.vault, pushed, lists).await?;
    notify_applied(on_applied, changed);
    let own = effective_ref(&lists)?;
    push_if_better(send, &lists, &own, &their_list).await?;
    let peer = match admit(&lists, &device_d, &remote_endpoint, local) {
        Ok(peer) => peer,
        Err(code) => return refuse(send, code, &device_d, &lists).await,
    };

    let own_transcript = transcript(
        &nonce_a,
        &nonce_d,
        &local.keys.endpoint_id,
        &remote_endpoint,
        &local.vault,
    );
    let accept = Message::Accept {
        device_a: local.keys.device_pubkey,
        schema: local.schema,
        list: own,
        sig_a: Signature(sign(local, &own_transcript)?),
    };
    write_frame(send, &accept, HANDSHAKE_FRAME_LIMIT).await?;
    Ok(peer)
}
