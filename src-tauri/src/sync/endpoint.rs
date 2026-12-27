//! The iroh endpoint of a vault session (spec 024, FR-009, FR-031,
//! research R6).
//!
//! One endpoint per session, built after unlocking with the stored endpoint
//! key and `presets::Minimal`: no n0 address publishing; addresses come
//! from presence (user story 1, step 5) into a `MemoryLookup`. A `Router`
//! accepts `haex-sync/1`; the accepting side opens the handshake stream.
//! Per device at most one connection lives: when both dial each other at
//! once, the connection dialed by the smaller endpoint id stays.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::address_lookup::MemoryLookup;
use iroh::endpoint::{presets, Connection};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, RelayMode, RelayUrl, SecretKey};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tokio_util::task::task_tracker::TaskTrackerToken;
use tokio_util::task::TaskTracker;

use crate::locks::lock_or_recover;
use crate::sync::connections::ConnectionRegistry;
use crate::sync::keys::DeviceKeys;
use crate::sync::problems::{DuplicateWatch, Problem};
use crate::sync::replica::Replica;
use crate::sync::wire::{RejectCode, SYNC_ALPN};

mod connection;
mod dns;
mod peers;
mod relays;

use connection::{connect_alpn, connect_sync, run_connection};
pub(in crate::sync) use dns::dns_resolver;

/// How long binding may take; it can hang on resolving iroh-Relays.
const BIND_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a refusing side waits for the refused peer to read the refusal and close, before
/// it closes itself.
const REFUSAL_GRACE: Duration = Duration::from_secs(2);
/// How long opening the handshake stream and the handshake may take together; a peer that keeps
/// the connection alive and never answers would hold it for good.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 10 } else { 30 });
/// The close reason for a connection dropped because another one to that device stays.
const DUPLICATE: &[u8] = b"duplicate";
/// How long the router may take to shut down at the session end.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// The environment variable of [`app_bind_addr`].
const E2E_LOOPBACK: &str = "HAEX_E2E_SYNC_LOOPBACK";

/// Where the app binds its endpoints: every interface (`None`). A debug build started with
/// `HAEX_E2E_SYNC_LOOPBACK=1` binds loopback only: the e2e suite sets it for the devices on Linux
/// beside an emulated phone (spec 043), so they reach the phone only through the run's iroh relay.
/// The emulator's own network loses a burst of large UDP packets and then the whole direct path,
/// which a real phone's network does not. A release build ignores the variable.
pub fn app_bind_addr() -> Option<SocketAddr> {
    let loopback = cfg!(debug_assertions) && std::env::var(E2E_LOOPBACK).as_deref() == Ok("1");
    loopback.then(|| SocketAddr::from(([127, 0, 0, 1], 0)))
}

/// How the endpoint reaches other devices.
#[derive(Debug, Clone)]
pub struct NodeConfig {
    pub relay_mode: RelayMode,
    /// Bind only this address instead of every interface; tests use
    /// loopback.
    pub bind_addr: Option<SocketAddr>,
    /// A token of the vault gate's tracker, held until nothing of the node is
    /// left: the router's accept loop and the sessions hold the replica, and
    /// an aborted shutdown leaves them to end on their own. The drain then
    /// waits for them, so the vault is not closed while the process exits.
    pub session: Option<TaskTrackerToken>,
}

/// Why the node could not start or connect.
#[derive(Debug, thiserror::Error)]
pub enum NodeError {
    #[error("binding the endpoint failed: {0}")]
    Bind(String),
    #[error("binding the endpoint timed out")]
    BindTimeout,
    #[error("connecting failed: {0}")]
    Connect(String),
}

/// A running endpoint with its sessions.
pub struct SyncNode {
    inner: Arc<Inner>,
    router: Router,
}

struct Inner {
    endpoint: Endpoint,
    /// Every connection of this endpoint with its path (spec 106), fed by the hook installed on
    /// the endpoint's builder.
    connections: Arc<ConnectionRegistry>,
    lookup: MemoryLookup,
    replica: Arc<Replica>,
    keys: Arc<DeviceKeys>,
    vault: [u8; 32],
    changed: watch::Receiver<u64>,
    bump: Arc<watch::Sender<u64>>,
    on_applied: Arc<dyn Fn(BTreeSet<String>) + Send + Sync>,
    cancel: CancellationToken,
    tracker: TaskTracker,
    /// Live connections per device key.
    peers: Mutex<HashMap<[u8; 32], Connection>>,
    /// The relay URLs last applied to `endpoint` (spec 024, FR-008):
    /// `Endpoint` has no getter for its own relay set, so this is the
    /// only record of it, seeded from the bind-time `RelayMode`.
    applied_relays: Mutex<Vec<RelayUrl>>,
    /// The relays every sync dial names besides what the address says (spec 105, research R1):
    /// the iroh-Relays in use, so a peer is found at any of them even when its address went
    /// stale. Set by the servers follower.
    dial_relays: Mutex<Vec<RelayUrl>>,
    /// Devices seen as duplicates lately; sync with them stays halted.
    duplicates: DuplicateWatch,
    /// Called when a device's problem was set or cleared (FR-034).
    devices_changed: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Called after a live session ended, so reconnect can replace it.
    session_ended: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Addresses being dialed right now: a dial to a device that is gone waits for the connect
    /// timeout, so dials run apart, each address at most once at a time. Keyed by the whole
    /// address, not the endpoint: a device that came back at a new address is dialed there at
    /// once, while the dial to its old one still waits.
    dialing: Mutex<HashSet<EndpointAddr>>,
    /// Devices this device's list does not name whose presence claimed a
    /// newer list, waiting to be dialed once to fetch it (FR-007).
    candidates: Mutex<HashMap<[u8; 32], EndpointAddr>>,
    /// See [`NodeConfig::session`]. The last field, so it drops after the
    /// replica.
    _session: Option<TaskTrackerToken>,
}

/// Most devices kept as candidates at once, so a flood of meetings cannot
/// make this device dial without end.
const MAX_CANDIDATES: usize = 16;

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncNode")
            .field("keys", &self.keys)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
struct SyncProtocol(Arc<Inner>);

impl ProtocolHandler for SyncProtocol {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        // Tracked, not just awaited inline: `Router::shutdown` aborts this
        // future right after the (default, no-op) `ProtocolHandler::shutdown`
        // resolves, with no grace period. Spawning onto `inner.tracker` moves
        // the actual session work to a task that keeps running independently
        // and that `SyncNode::shutdown`'s own `tracker.wait()` waits for, so
        // it can still observe `cancel` and close the connection cleanly.
        let inner = Arc::clone(&self.0);
        inner
            .tracker
            .spawn(run_connection(Arc::clone(&inner), connection, Side::Accept));
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Accept,
    Dial,
}

impl SyncNode {
    /// Binds the endpoint and starts accepting.
    pub async fn bind(
        replica: Arc<Replica>,
        keys: DeviceKeys,
        vault: [u8; 32],
        config: NodeConfig,
        on_applied: Arc<dyn Fn(BTreeSet<String>) + Send + Sync>,
    ) -> Result<Self, NodeError> {
        Self::bind_with(
            replica,
            keys,
            vault,
            config,
            on_applied,
            Protocols::default(),
        )
        .await
    }

    /// [`Self::bind`], accepting `protocols` beside `haex-sync/1`.
    pub async fn bind_with(
        replica: Arc<Replica>,
        keys: DeviceKeys,
        vault: [u8; 32],
        config: NodeConfig,
        on_applied: Arc<dyn Fn(BTreeSet<String>) + Send + Sync>,
        protocols: Protocols,
    ) -> Result<Self, NodeError> {
        let lookup = MemoryLookup::new();
        let connections = Arc::new(ConnectionRegistry::default());
        let initial_relays = config.relay_mode.relay_map().urls::<Vec<RelayUrl>>();
        let mut builder = Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::from_bytes(&keys.endpoint_secret))
            .alpns(vec![SYNC_ALPN.to_vec()])
            .relay_mode(config.relay_mode)
            .dns_resolver(dns_resolver())
            .address_lookup(lookup.clone())
            .hooks(connections.hooks());
        if let Some(addr) = config.bind_addr {
            builder = builder
                .clear_ip_transports()
                .bind_addr(addr)
                .map_err(|e| NodeError::Bind(e.to_string()))?;
        }
        let endpoint = tokio::time::timeout(BIND_TIMEOUT, builder.bind())
            .await
            .map_err(|_| NodeError::BindTimeout)?
            .map_err(|e| NodeError::Bind(e.to_string()))?;

        let (bump, changed) = watch::channel(0u64);
        let inner = Arc::new(Inner {
            endpoint: endpoint.clone(),
            connections,
            lookup,
            replica,
            keys: Arc::new(keys),
            vault,
            changed,
            bump: Arc::new(bump),
            on_applied,
            cancel: CancellationToken::new(),
            tracker: TaskTracker::new(),
            peers: Mutex::new(HashMap::new()),
            applied_relays: Mutex::new(initial_relays.clone()),
            dial_relays: Mutex::new(initial_relays),
            duplicates: DuplicateWatch::default(),
            devices_changed: Mutex::new(None),
            session_ended: Mutex::new(None),
            candidates: Mutex::new(HashMap::new()),
            dialing: Mutex::new(HashSet::new()),
            _session: config.session,
        });
        let tasks = NodeTasks {
            tracker: inner.tracker.clone(),
            cancel: inner.cancel.clone(),
        };
        let router = Router::builder(endpoint).accept(SYNC_ALPN, SyncProtocol(Arc::clone(&inner)));
        let router = protocols.register(router, &tasks).spawn();
        Ok(Self { inner, router })
    }

    /// This endpoint's address, for presence and tests.
    pub fn addr(&self) -> EndpointAddr {
        self.inner.endpoint.addr()
    }

    /// Dials a device at `addr` and runs the session in the background.
    pub async fn connect(&self, addr: EndpointAddr) -> Result<(), NodeError> {
        let connection = connect_sync(&self.inner, addr).await?;
        let inner = Arc::clone(&self.inner);
        self.inner
            .tracker
            .spawn(run_connection(inner, connection, Side::Dial));
        Ok(())
    }

    /// Dials a device at `addr` in the background, then runs the session. Returns at once: a
    /// device that is gone keeps its dial waiting for the connect timeout, which must not hold
    /// up the dials to the others. Does nothing while a dial to that address is under way.
    pub fn dial(&self, addr: EndpointAddr) {
        let mut dialing = lock_or_recover(&self.inner.dialing);
        if !dialing.insert(addr.clone()) {
            return;
        }
        drop(dialing);
        let inner = Arc::clone(&self.inner);
        self.inner.tracker.spawn(async move {
            let connected = connect_sync(&inner, addr.clone()).await;
            lock_or_recover(&inner.dialing).remove(&addr);
            match connected {
                Ok(connection) => run_connection(inner, connection, Side::Dial).await,
                Err(error) => log::info!("sync: dialing a device did not succeed yet: {error}"),
            }
        });
    }

    /// Dials `addr` on the link protocol and hands the connection to the
    /// caller, which runs the exchange itself (user story 5: the main device
    /// dials the new installation).
    pub async fn dial_link(&self, addr: EndpointAddr) -> Result<Connection, NodeError> {
        self.dial_alpn(addr, crate::sync::wire::LINK_ALPN).await
    }

    /// Tells every session that this device's progress may have moved, as
    /// after a local commit. Close signals collapse into one.
    pub fn local_changed(&self) {
        self.inner.bump.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// Every connection of this endpoint, whichever protocol it runs (spec 106).
    pub fn connections(&self) -> &Arc<ConnectionRegistry> {
        &self.inner.connections
    }

    /// This device's own key, which is on its device list but never a peer.
    pub fn device_pubkey(&self) -> [u8; 32] {
        self.inner.keys.device_pubkey
    }

    /// Ends every session and closes the endpoint (FR-031).
    pub async fn shutdown(&self) {
        self.inner.cancel.cancel();
        self.inner.tracker.close();
        if tokio::time::timeout(SHUTDOWN_TIMEOUT, self.router.shutdown())
            .await
            .is_err()
        {
            log::warn!("sync: the endpoint did not shut down within {SHUTDOWN_TIMEOUT:?}");
        }
        if tokio::time::timeout(SHUTDOWN_TIMEOUT, self.inner.tracker.wait())
            .await
            .is_err()
        {
            log::warn!(
                "sync: {SHUTDOWN_TIMEOUT:?} was not enough for every session to end; \
                 some may keep running in the background"
            );
        }
    }
}

#[path = "endpoint_devices.rs"]
mod devices;

#[path = "endpoint_protocols.rs"]
mod protocols;
pub use protocols::{NodeTasks, Protocols};

#[cfg(test)]
#[path = "endpoint_tests.rs"]
mod tests;
