//! Every iroh connection of the app, with the path it runs on (spec 106, research R1).
//!
//! One [`ConnectionRegistry`] per endpoint, fed by one iroh hook ([`ConnectionHooks`]): iroh calls
//! it for every incoming and outgoing connection once the handshake is done, so no feature reads a
//! path itself. What "local", "internet" and "relay" mean is decided in one place, [`classify`];
//! the interface gets only the class, never an address (FR-007).

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::{Stream, StreamExt};
use iroh::endpoint::{AfterHandshakeOutcome, Connection, EndpointHooks, PathEvent};
use iroh::TransportAddr;
use serde::Serialize;
use ts_rs::TS;

use crate::sync::keys;
use crate::sync::link::address_classes::AddressClasses;
use crate::sync::wire::{EXT_PEER_ALPN, FILES_ALPN, LINK_ALPN, LINK_RESUME_ALPN, SYNC_ALPN};

/// How a connection reaches the other device, as far as the user needs to know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectionPath {
    /// No path is selected yet.
    None,
    /// Straight to the device, on the local network.
    Local,
    /// Straight to the device, over the internet.
    Internet,
    /// Through an iroh-Relay; `host` is its host name and nothing else.
    Relay { host: String },
}

/// What a connection is used for, from its ALPN.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Link,
    Sync,
    Files,
    Extensions,
}

/// One open connection, as the interface reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct ConnectionEntry {
    /// Hex endpoint id of the other device: the key the interface looks it up by.
    pub remote_id: String,
    pub purpose: Purpose,
    pub path: ConnectionPath,
}

/// The class of the selected path `selected`.
pub fn classify(selected: Option<&TransportAddr>) -> ConnectionPath {
    match selected {
        None => ConnectionPath::None,
        Some(TransportAddr::Relay(url)) => ConnectionPath::Relay {
            host: url.host_str().unwrap_or_default().to_string(),
        },
        Some(TransportAddr::Ip(addr)) if is_local(addr.ip()) => ConnectionPath::Local,
        Some(TransportAddr::Ip(_)) => ConnectionPath::Internet,
        // iroh may add transports; one this build does not know is not the local network.
        Some(_) => ConnectionPath::Internet,
    }
}

/// Private, link-local and loopback addresses. The shared address space `100.64.0.0/10` is not
/// among them: an overlay network is not the local network (research R1).
fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_local_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(mapped) => is_local_v4(mapped),
            None => is_local_v6(v6),
        },
    }
}

fn is_local_v4(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local() || ip.is_loopback()
}

fn is_local_v6(ip: Ipv6Addr) -> bool {
    let first = ip.segments()[0];
    ip.is_loopback() || first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80
}

/// What a connection on `alpn` is for; `None` for one the app does not know, which is then not
/// listed rather than guessed.
pub fn purpose_of(alpn: &[u8]) -> Option<Purpose> {
    match alpn {
        SYNC_ALPN => Some(Purpose::Sync),
        FILES_ALPN => Some(Purpose::Files),
        EXT_PEER_ALPN => Some(Purpose::Extensions),
        // Continuing a link is the link: its connection is shown where the link is.
        LINK_ALPN | LINK_RESUME_ALPN => Some(Purpose::Link),
        _ => None,
    }
}

struct Entry {
    remote: [u8; 32],
    purpose: Purpose,
    path: ConnectionPath,
}

/// Told the hex id of a remote whose entries changed.
type ChangeSink = Arc<dyn Fn(String) + Send + Sync>;

/// The open connections of one endpoint, by the connection's stable id, so that two connections to
/// one device are never mixed up.
#[derive(Default)]
pub struct ConnectionRegistry {
    entries: Mutex<HashMap<usize, Entry>>,
    on_change: Mutex<Option<ChangeSink>>,
}

impl std::fmt::Debug for ConnectionRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectionRegistry").finish_non_exhaustive()
    }
}

impl ConnectionRegistry {
    /// The open connections to `remote`, or every one when it is `None`, in a fixed order.
    pub fn entries_of(&self, remote: Option<&[u8; 32]>) -> Vec<ConnectionEntry> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let mut found: Vec<_> = entries
            .values()
            .filter(|entry| remote.is_none_or(|wanted| &entry.remote == wanted))
            .map(|entry| (entry.remote, entry.purpose, entry.path.clone()))
            .collect();
        found.sort_by_key(|entry| (entry.0, entry.1));
        found
            .into_iter()
            .map(|(remote, purpose, path)| ConnectionEntry {
                remote_id: keys::hex(&remote),
                purpose,
                path,
            })
            .collect()
    }

    /// Calls `sink` with the remote's hex id whenever an entry of it appears, disappears or
    /// changes its class. Replaces an earlier sink. The sink runs on the task that follows the
    /// connection, so it must not block.
    pub fn on_change(&self, sink: ChangeSink) {
        *self.on_change.lock().unwrap_or_else(|e| e.into_inner()) = Some(sink);
    }

    /// The hook to install on the endpoint's builder.
    pub fn hooks(self: &Arc<Self>) -> ConnectionHooks {
        ConnectionHooks(Arc::clone(self))
    }

    fn notify(&self, remote: &[u8; 32]) {
        let sink = self
            .on_change
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(sink) = sink {
            sink(keys::hex(remote));
        }
    }

    fn insert(&self, key: usize, entry: Entry) {
        let remote = entry.remote;
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, entry);
        self.notify(&remote);
    }

    /// Stores a new class; tells nobody when it is the one already held.
    fn set_path(&self, key: usize, path: ConnectionPath) {
        let remote = {
            let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            match entries.get_mut(&key) {
                Some(entry) if entry.path != path => {
                    entry.path = path;
                    entry.remote
                }
                _ => return,
            }
        };
        self.notify(&remote);
    }

    fn remove(&self, key: usize) {
        let removed = self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
        if let Some(entry) = removed {
            self.notify(&entry.remote);
        }
    }
}

/// Lists one connection from its first reading until `feed`, the selected path's class on every
/// change, ends with the connection; then takes it off the list again.
pub(crate) async fn follow(
    registry: &ConnectionRegistry,
    key: usize,
    remote: [u8; 32],
    purpose: Purpose,
    first: ConnectionPath,
    feed: impl Stream<Item = ConnectionPath>,
) {
    log::info!(
        "sync: the {purpose:?} connection to {} starts on {first:?}",
        keys::hex(&remote[..4])
    );
    registry.insert(
        key,
        Entry {
            remote,
            purpose,
            path: first,
        },
    );
    futures::pin_mut!(feed);
    while let Some(path) = feed.next().await {
        log::info!(
            "sync: the {purpose:?} connection to {} now runs on {path:?}",
            keys::hex(&remote[..4])
        );
        registry.set_path(key, path);
    }
    registry.remove(key);
}

/// iroh's hook: lists every connection once its handshake is done.
#[derive(Debug, Clone)]
pub struct ConnectionHooks(Arc<ConnectionRegistry>);

impl EndpointHooks for ConnectionHooks {
    async fn after_handshake<'a>(&'a self, conn: &'a Connection) -> AfterHandshakeOutcome {
        let Some(purpose) = purpose_of(conn.alpn()) else {
            log::debug!("sync: a connection on an unknown protocol is not listed");
            return AfterHandshakeOutcome::accept();
        };
        let key = conn.stable_id();
        let remote = *conn.remote_id().as_bytes();
        // The events first, then the snapshot: a change between the two is read twice, never missed.
        let events = conn.path_events();
        let mut selected = selected_addr(conn);
        let first = classify(selected.as_ref());
        // Never a strong `Connection` here: it would keep the connection open (iroh's hook docs).
        let weak = conn.weak_handle();
        let registry = Arc::clone(&self.0);
        let started = std::time::Instant::now();
        if purpose == Purpose::Link {
            tokio::spawn(nat::sample(conn.weak_handle()));
        }
        tokio::spawn(async move {
            let feed = events.filter_map(move |event| {
                if purpose == Purpose::Link {
                    if let Some(line) = link_path_line(&event, started.elapsed()) {
                        log::info!("{line}");
                    }
                }
                let next = apply(&mut selected, event, || {
                    weak.upgrade().map(|conn| selected_addr(&conn))
                });
                std::future::ready(next)
            });
            follow(&registry, key, remote, purpose, first, feed).await;
        });
        AfterHandshakeOutcome::accept()
    }
}

/// The class of a path's remote address for the log: `relay`, or the class of the IP address
/// (never the address itself, spec 098).
fn path_class(addr: &TransportAddr) -> String {
    match addr {
        TransportAddr::Relay(_) => "relay".to_string(),
        TransportAddr::Ip(ip) => AddressClasses::class_name(ip).to_string(),
        _ => "other transport".to_string(),
    }
}

/// The log line of one event of a link's path, `elapsed` after the connection (spec 106, FR-009):
/// a path opening and closing is what shows whether a direct path was tried at all.
fn path_line(what: &str, addr: &TransportAddr, elapsed: Duration) -> String {
    format!(
        "sync: link path {what} after {:.1} s: {}",
        elapsed.as_secs_f64(),
        path_class(addr)
    )
}

/// [`path_line`] for an iroh path event; `None` for one that carries no path to name.
fn link_path_line(event: &PathEvent, elapsed: Duration) -> Option<String> {
    match event {
        PathEvent::Opened { remote_addr, .. } => Some(path_line("opened", remote_addr, elapsed)),
        PathEvent::Closed { remote_addr, .. } => Some(path_line("closed", remote_addr, elapsed)),
        PathEvent::Selected { remote_addr, .. } => {
            Some(path_line("selected", remote_addr, elapsed))
        }
        PathEvent::Lagged { missed, .. } => Some(format!(
            "sync: link path events: {missed} missed after {:.1} s",
            elapsed.as_secs_f64()
        )),
        _ => None,
    }
}

/// The address of the selected path of `conn`, if one is.
fn selected_addr(conn: &Connection) -> Option<TransportAddr> {
    conn.paths()
        .iter()
        .find(|path| path.is_selected())
        .map(|path| path.remote_addr().clone())
}

/// Applies one path event to the selected address; `Some(class)` when the class may have changed.
/// Only a `Selected` carries the new address itself. Any other event, a path opening or closing or
/// events lost to a lagging reader, can change what the connection sends on without a `Selected`
/// following, so `reread` asks the connection itself (`None` when it is gone).
fn apply(
    selected: &mut Option<TransportAddr>,
    event: PathEvent,
    reread: impl FnOnce() -> Option<Option<TransportAddr>>,
) -> Option<ConnectionPath> {
    match event {
        PathEvent::Selected { remote_addr, .. } => *selected = Some(remote_addr),
        _ => *selected = reread()?,
    }
    Some(classify(selected.as_ref()))
}

/// What a connection sends on now, for a caller that needs the round trip time as well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedRoute {
    pub path: ConnectionPath,
    pub rtt_ms: u32,
}

/// The selected path of `connection` and its round trip time; `None` while none is selected.
pub fn selected_route(connection: &Connection) -> Option<SelectedRoute> {
    let paths = connection.paths();
    let path = paths.iter().find(|path| path.is_selected())?;
    Some(SelectedRoute {
        path: classify(Some(path.remote_addr())),
        rtt_ms: u32::try_from(path.rtt().as_millis()).unwrap_or(u32::MAX),
    })
}

/// The address of the other end of `connection` as its open paths name it, as bytes (postcard of
/// the iroh address), for dialing the device again later (spec 106, research R4). Holds addresses:
/// it is stored in an encrypted vault and never logged or shown.
pub fn remote_addr_bytes(connection: &Connection) -> Vec<u8> {
    let addrs = connection
        .paths()
        .iter()
        .map(|path| path.remote_addr().clone())
        .collect::<Vec<_>>();
    let addr = iroh::EndpointAddr::from_parts(connection.remote_id(), addrs);
    postcard::to_allocvec(&addr).unwrap_or_default()
}

/// The paths a connection has open as `relay` or `ip`, the selected one marked `*`, for the log:
/// which route a session started on, and where it ended.
pub fn path_kinds(connection: &Connection) -> String {
    connection
        .paths()
        .iter()
        .map(|path| {
            let kind = if path.is_relay() { "relay" } else { "ip" };
            let selected = if path.is_selected() { "*" } else { "" };
            format!("{kind}{selected}")
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[path = "connections_nat.rs"]
mod nat;

#[cfg(test)]
#[path = "connections_tests.rs"]
mod tests;
