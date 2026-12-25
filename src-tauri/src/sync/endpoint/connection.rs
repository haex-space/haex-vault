//! Opening connections to a device and running the handshake and session of one connection.

use super::devices::{
    clear_problem, mark_seen, note_failure, notify_devices_changed, record_peer_schema,
};
use super::{Inner, NodeError, Side, DUPLICATE, HANDSHAKE_TIMEOUT, REFUSAL_GRACE};
use crate::locks::lock_or_recover;
use crate::sync::connections::{self};
use crate::sync::handshake::{self, local_schema, Local, Peer};
use crate::sync::session::{self, SessionContext};
use crate::sync::wire::{ErrorCode, SYNC_ALPN};
use iroh::endpoint::Connection;
use iroh::{EndpointAddr, RelayUrl};
use std::sync::Arc;

/// Opens a connection to `addr` on the sync protocol, through every relay the node dials with
/// besides the ones the address names (spec 105, research R1).
pub(super) async fn connect_sync(
    inner: &Inner,
    addr: EndpointAddr,
) -> Result<Connection, NodeError> {
    let relays = lock_or_recover(&inner.dial_relays).clone();
    connect_alpn(inner, with_relays(addr, &relays), SYNC_ALPN).await
}

/// `addr` with every relay of `relays` it does not name yet, and what it named besides kept.
pub(super) fn with_relays(mut addr: EndpointAddr, relays: &[RelayUrl]) -> EndpointAddr {
    for relay in relays {
        if !addr.relay_urls().any(|named| named == relay) {
            addr = addr.with_relay_url(relay.clone());
        }
    }
    addr
}

/// Opens a connection to `addr` on `alpn`, keeping the address for iroh.
pub(super) async fn connect_alpn(
    inner: &Inner,
    addr: EndpointAddr,
    alpn: &[u8],
) -> Result<Connection, NodeError> {
    inner.lookup.add_endpoint_info(addr.clone());
    inner
        .endpoint
        .connect(addr, alpn)
        .await
        .map_err(|e| NodeError::Connect(e.to_string()))
}

/// Handshake, then the session, for one connection.
pub(super) async fn run_connection(inner: Arc<Inner>, connection: Connection, side: Side) {
    let remote = *connection.remote_id().as_bytes();
    let local = Local {
        keys: &inner.keys,
        vault: inner.vault,
        schema: local_schema(),
    };
    // The other side's version state, kept for the device list whether the handshake accepts or
    // refuses it (spec 059 FR-005, FR-006): written once the handshake is over, so a device a
    // pushed list just added is already on the list.
    let seen_schema = std::sync::Mutex::new(None);
    let on_schema = |schema| *lock_or_recover(&seen_schema) = Some(schema);
    let exchange = async {
        let streams = match side {
            Side::Accept => connection.open_bi().await,
            Side::Dial => connection.accept_bi().await,
        };
        let (mut send, mut recv) = match streams {
            Ok(streams) => streams,
            Err(error) => {
                log::debug!("sync: no handshake stream: {error}");
                return None;
            }
        };
        let handshake = match side {
            Side::Accept => {
                handshake::accept_with(
                    &mut send,
                    &mut recv,
                    &inner.replica,
                    &local,
                    remote,
                    inner.on_applied.as_ref(),
                    &on_schema,
                )
                .await
            }
            Side::Dial => {
                handshake::dial_with(
                    &mut send,
                    &mut recv,
                    &inner.replica,
                    &local,
                    remote,
                    inner.on_applied.as_ref(),
                    &on_schema,
                )
                .await
            }
        };
        Some((send, recv, handshake))
    };
    let Ok(exchanged) = tokio::time::timeout(HANDSHAKE_TIMEOUT, exchange).await else {
        log::info!("sync: the handshake did not finish within {HANDSHAKE_TIMEOUT:?}");
        connection.close(ErrorCode::Closed.as_u32().into(), b"timeout");
        return;
    };
    let Some((mut send, recv, handshake)) = exchanged else {
        return;
    };
    let seen = lock_or_recover(&seen_schema).take();
    if let Some(schema) = seen {
        record_peer_schema(&inner, remote, schema).await;
    }
    let peer = match handshake {
        Ok(peer) => peer,
        Err(error) => {
            log::info!("sync: handshake failed: {error}");
            note_failure(&inner, &error, remote).await;
            let _ = send.finish();
            if side == Side::Accept {
                // What this side wrote last — the lists it pushed and the refusal — must reach
                // the peer before the connection closes, or the peer sees only "connection
                // lost" and never learns, for example, that it was removed (FR-034). The peer
                // closes when it has read it.
                let _ = tokio::time::timeout(REFUSAL_GRACE, connection.closed()).await;
            }
            connection.close(handshake_close_code(&error).as_u32().into(), b"rejected");
            return;
        }
    };
    if inner.duplicates.holds(&peer.device_pubkey) {
        connection.close(ErrorCode::Rejected.as_u32().into(), DUPLICATE);
        return;
    }
    clear_problem(&inner, peer.device_pubkey).await;
    if !register(&inner, &peer, &connection, side, remote) {
        connection.close(ErrorCode::Closed.as_u32().into(), DUPLICATE);
        return;
    }
    log::info!(
        "sync: session with {} started ({side:?}), paths {}",
        crate::sync::keys::hex(&peer.device_pubkey[..4]),
        connections::path_kinds(&connection)
    );
    // The device is online now: its time is now, and the list shows it.
    mark_seen(&inner, peer.device_pubkey).await;
    notify_devices_changed(&inner);

    let ctx = SessionContext {
        replica: Arc::clone(&inner.replica),
        keys: Arc::clone(&inner.keys),
        vault: inner.vault,
        changed: inner.changed.clone(),
        bump: Arc::clone(&inner.bump),
        on_applied: Arc::clone(&inner.on_applied),
        on_devices_changed: {
            let inner = Arc::clone(&inner);
            Arc::new(move || notify_devices_changed(&inner))
        },
        cancel: inner.cancel.child_token(),
    };
    session::run(ctx, connection.clone(), send, recv, peer.clone()).await;
    log::info!(
        "sync: session with {} ended, paths {}",
        crate::sync::keys::hex(&peer.device_pubkey[..4]),
        connections::path_kinds(&connection)
    );

    let was_live = {
        let mut peers = lock_or_recover(&inner.peers);
        let live = peers
            .get(&peer.device_pubkey)
            .is_some_and(|live| live.stable_id() == connection.stable_id());
        if live {
            peers.remove(&peer.device_pubkey);
        }
        live
    };
    if was_live {
        // The last moment it was online is when the session ended.
        mark_seen(&inner, peer.device_pubkey).await;
        notify_devices_changed(&inner);
        // A peer that closed this one as a duplicate keeps another connection to this device,
        // possibly one of this device's previous process it has not seen end yet; dialing again
        // at once would only be refused again, and the stream of dials keeps that stale
        // connection from timing out. The peer dials itself once it notices.
        if !closed_as_duplicate(&connection) {
            let hook = lock_or_recover(&inner.session_ended).clone();
            if let Some(hook) = hook {
                hook();
            }
        }
    }
}

/// Whether the peer closed `connection` because it keeps another one to this device.
pub(super) fn closed_as_duplicate(connection: &Connection) -> bool {
    matches!(
        connection.close_reason(),
        Some(iroh::endpoint::ConnectionError::ApplicationClosed(close))
            if close.reason.as_ref() == DUPLICATE
    )
}

/// The code to close the connection with: a wire error keeps its own
/// (already distinct) code, everything else collapses to one of the two
/// handshake-level codes.
pub(super) fn handshake_close_code(error: &handshake::HandshakeError) -> ErrorCode {
    match error {
        handshake::HandshakeError::Wire(e) => e.code(),
        handshake::HandshakeError::Refused(_)
        | handshake::HandshakeError::RefusedByPeer(_)
        | handshake::HandshakeError::Halted { .. } => ErrorCode::Rejected,
        handshake::HandshakeError::Protocol(_)
        | handshake::HandshakeError::NoDeviceList
        | handshake::HandshakeError::Crdt(_)
        | handshake::HandshakeError::Join(_)
        | handshake::HandshakeError::Signing(_) => ErrorCode::Protocol,
    }
}

/// Keeps one connection per device: the one dialed by the smaller endpoint
/// id. Returns whether `connection` is the one to keep.
pub(super) fn register(
    inner: &Inner,
    peer: &Peer,
    connection: &Connection,
    side: Side,
    remote: [u8; 32],
) -> bool {
    let own = inner.keys.endpoint_id;
    let dialer = if side == Side::Dial { own } else { remote };
    let preferred = dialer == own.min(remote);
    let mut peers = lock_or_recover(&inner.peers);
    match peers.get(&peer.device_pubkey) {
        Some(existing) if existing.close_reason().is_none() && !preferred => false,
        Some(existing) => {
            if existing.stable_id() != connection.stable_id() {
                existing.close(ErrorCode::Closed.as_u32().into(), DUPLICATE);
            }
            peers.insert(peer.device_pubkey, connection.clone());
            true
        }
        None => {
            peers.insert(peer.device_pubkey, connection.clone());
            true
        }
    }
}
