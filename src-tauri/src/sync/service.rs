//! The sync service of an open vault (spec 024, FR-031, FR-032).
//!
//! One service runs per vault session, as tracked work of the vault gate: it
//! ends when the close starts, within the drain limits of spec 013. It binds
//! this device's iroh endpoint ([`SyncNode`]) once, then wakes on every
//! committed `VaultDb` write (`VaultGate::sync_notify`) to tell already
//! connected devices this device's progress may have moved; wake-ups that
//! arrive close together collapse into one round. Presence (T037) and
//! reconnect (T039) run alongside the same wake loop.
//!
//! A relay that cannot be reached, or an endpoint that fails to bind, never
//! blocks the vault open or the close (Constitution VII, FR-031): both are
//! logged and this session simply does not sync.

use crate::sync::admission::consent_questions::AdmissionQuestions;
use std::sync::Arc;

use iroh::RelayMode;
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tokio_util::task::task_tracker::TaskTrackerToken;

use crate::error::Result;
use crate::extensions::host::ExtensionHost;
use crate::files::peer::connect::Connections;
use crate::sync::connection_commands;
use crate::sync::endpoint::{NodeConfig, SyncNode};
use crate::sync::events::{self, LINK_HOST_STATE_CHANGED, SYNC_DEVICES_CHANGED};
use crate::sync::keys::DeviceKeys;
use crate::sync::link::host_task::LinkHost;
use crate::sync::link::resume_protocol::ResumeEvent;
use crate::sync::registry::{SyncRegistry, SyncRuntime};
use crate::sync::replica::Replica;
use crate::sync::resume::Wakeups;
use crate::sync::servers_follow::ServersFollower;
use crate::sync::service_protocols::{
    file_protocols, peer_protocols, resume_protocols, FilesDeps, PeerDeps,
};
use crate::vault_gate::VaultGate;

mod active_instance;
mod applied_events;

pub use active_instance::start_for_active_instance;
use applied_events::applied_event_sink;

/// Everything [`SyncService::start`] needs, already resolved by the caller:
/// keys and the vault pubkey come from genesis, which already ran when the
/// vault opened (spec 024); the relay mode comes from the settings
/// ([`crate::sync::servers`], T038). Generic over `R: Runtime` like
/// [`events::emit`], so a test can pass `tauri::test::MockRuntime`'s handle.
pub struct SyncDeps<R: Runtime> {
    pub replica: Arc<Replica>,
    pub keys: DeviceKeys,
    pub vault: [u8; 32],
    pub relay_mode: RelayMode,
    /// Nostr relays presence connects to (T037).
    pub nostr_relays: Vec<String>,
    /// [`crate::sync::endpoint::app_bind_addr`] in the app (every interface);
    /// tests pin this to loopback, like [`crate::sync::endpoint`]'s own tests do.
    pub bind_addr: Option<std::net::SocketAddr>,
    pub app: AppHandle<R>,
    /// What the channels between extensions need (spec 057); `None` runs the sync alone.
    pub peers: Option<PeerDeps>,
    /// What serving files to other devices needs (spec 056); `None` serves none.
    pub files: Option<FilesDeps>,
}

/// How often a session checks for devices presence knows an address for but
/// this session has not connected to yet (spec 024, FR-010).
const RECONNECT_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);

/// The least time between two reconnect passes. The end of a session wakes
/// reconnect, and a peer that refuses this device (as a duplicate while it
/// still holds the session of this device's earlier process) ends every new
/// session at once: without a gap that dials it again and again, about
/// fifty times a second.
const RECONNECT_MIN_GAP: std::time::Duration = std::time::Duration::from_secs(2);

/// Keeps reconnect passes [`RECONNECT_MIN_GAP`] apart. The first wake runs at
/// once; wakes during the gap are left to the pass at its end (a [`Notify`]
/// keeps at most one of them).
#[derive(Default)]
struct ReconnectPace {
    last: Option<tokio::time::Instant>,
}

impl ReconnectPace {
    /// Waits until a pass may start, and counts it as started.
    async fn ready(&mut self) {
        if let Some(last) = self.last {
            tokio::time::sleep_until(last + RECONNECT_MIN_GAP).await;
        }
        self.last = Some(tokio::time::Instant::now());
    }
}

/// Handle to the running service. Currently a marker: nothing outside this
/// module needs to reach the bound [`SyncNode`] yet (a later spec-024 story
/// adds `sync_status`).
#[derive(Clone)]
pub struct SyncService;

impl SyncService {
    /// Starts the service as tracked session work of `gate`.
    pub fn start<R: Runtime>(gate: &VaultGate, deps: SyncDeps<R>) -> Result<Self> {
        let notify = gate.sync_notify();
        let token = gate.token();
        let session = gate.tracker_token()?;
        gate.spawn(run(notify, token, session, deps))?;
        Ok(Self)
    }
}

/// The service body: binds the endpoint, then runs the commit-notify,
/// presence and reconnect loops until `token` is cancelled, and shuts the
/// endpoint down.
async fn run<R: Runtime>(
    notify: Arc<Notify>,
    token: CancellationToken,
    session: TaskTrackerToken,
    deps: SyncDeps<R>,
) {
    let replica = Arc::clone(&deps.replica);
    let presence_keys = deps.keys.clone();
    let vault = deps.vault;
    let nostr_relays = deps.nostr_relays;
    let bind_addr = deps.bind_addr;
    let devices_app = deps.app.clone();
    let link_app = deps.app.clone();
    let registry = deps
        .app
        .try_state::<Arc<SyncRegistry>>()
        .map(|state| Arc::clone(&*state));
    // Presence also wants to know when a pulled device list changed the content key, so it
    // subscribes to the new mailbox at once instead of on its next tick.
    let (changed_tx, changed_rx) = tokio::sync::watch::channel(0u64);
    let changed_tx = Arc::new(changed_tx);
    // Spec 105: the server lists follow a change that arrives by sync, so the sink wakes the
    // follower; the presence loop gets the Nostr-Relays through the channel the follower feeds.
    let servers_wake = Arc::new(Notify::new());
    let (nostr_tx, nostr_rx) = tokio::sync::watch::channel(nostr_relays.clone());
    let on_applied = applied_event_sink(
        deps.app,
        Arc::clone(&replica),
        presence_keys.clone(),
        vault,
        Arc::clone(&changed_tx),
        Arc::clone(&servers_wake),
        Arc::clone(&notify),
    );
    let config = NodeConfig {
        relay_mode: deps.relay_mode,
        bind_addr,
        session: Some(session),
    };
    let peer_host = deps.peers.as_ref().map(|peers| Arc::clone(&peers.host));
    let (peer_protocols, peer_ctx) = peer_protocols(deps.peers, &deps.keys, vault, &devices_app);
    let (protocols, files) = file_protocols(peer_protocols, deps.files, &deps.keys, vault);
    // Spec 106: a link the new device broke off is continued on its own protocol.
    let (protocols, resume_events, resume_host) =
        resume_protocols(protocols, &deps.replica, &deps.keys, vault);
    // Spec 056: the shares this device serves follow the vault's changes.
    let served_loop = crate::files::share::served::follow(files.clone());
    let node = match SyncNode::bind_with(
        deps.replica,
        deps.keys,
        deps.vault,
        config,
        on_applied,
        protocols,
    )
    .await
    {
        Ok(node) => node,
        Err(error) => {
            log::warn!("sync: the endpoint did not bind, this session will not sync: {error}");
            token.cancelled().await;
            return;
        }
    };

    let node = Arc::new(node);
    let servers = Arc::new(ServersFollower::new(
        Arc::clone(&replica),
        nostr_tx,
        servers_wake,
    ));
    // Spec 057: joining a lobby dials from this endpoint.
    if let (Some(host), Some(ctx)) = (&peer_host, peer_ctx) {
        host.peers.attach(ctx, &node);
    }
    // Spec 057: nothing of the session's channels outlives it, an aborted drain included. The
    // attached context holds a `VaultDb`, so a context left behind kept the gate's tracker from
    // emptying and every close that aborted this service ended as stuck.
    let channels = ClearChannelsOnDrop(peer_host);
    let devices_changed_app = devices_app.clone();
    let devices_changed = Arc::new(Notify::new());
    let questions_wake = Arc::clone(&devices_changed);
    node.on_devices_changed(Arc::new(move || {
        events::emit(&devices_changed_app, SYNC_DEVICES_CHANGED, ());
        questions_wake.notify_one();
    }));
    // Presence, the end of a session and the app coming back (spec 043) wake reconnect, so a
    // device that just appeared or came back is dialed without waiting out the tick.
    let session_cancel = token.child_token();
    let wakeups = Wakeups::new(session_cancel.clone());
    let reconnect_now = Arc::clone(&wakeups.reconnect);
    let reconnect_on_end = Arc::clone(&reconnect_now);
    node.on_session_ended(Arc::new(move || reconnect_on_end.notify_one()));

    // Commands reach the running node through the registry (linking a
    // device); it is cleared again when this service ends.
    let runtime = Arc::new(SyncRuntime {
        node: Arc::clone(&node),
        replica: Arc::clone(&replica),
        keys: presence_keys.clone(),
        vault,
        nostr_relays: nostr_relays.clone(),
        servers: Arc::clone(&servers),
        cancel: session_cancel,
        resume: resume_host,
        link: LinkHost::new(Arc::new(move |status| {
            events::emit(&link_app, LINK_HOST_STATE_CHANGED, status);
        })),
        wake: {
            let (node, changed_tx) = (Arc::clone(&node), Arc::clone(&changed_tx));
            Arc::new(move || {
                node.local_changed();
                changed_tx.send_modify(|n| *n = n.wrapping_add(1));
            })
        },
        wakeups: wakeups.clone(),
        files: files.map(|ctx| Arc::new(Connections::new(Arc::clone(&node), ctx))),
    });
    if let Some(registry) = &registry {
        registry.set(Arc::clone(&runtime));
    }
    // Spec 126: an open request to join the vault is also a question in the consent register.
    // Weakly, as below.
    let decided = {
        let runtime = Arc::downgrade(&runtime);
        Arc::new(move || {
            if let Some(runtime) = runtime.upgrade() {
                (runtime.wake)();
                runtime.node.announce_devices_changed();
            }
        })
    };
    tokio::spawn(
        AdmissionQuestions::new(Arc::clone(&replica), presence_keys.clone(), decided).follow(
            devices_changed,
            changed_tx.subscribe(),
            runtime.cancel.clone(),
        ),
    );
    // A continued link that ended with the list published is a link like any other: the session
    // and presence learn of the new device the way they do after a first exchange (FR-007).
    // Only weakly: the node owns the router, the router the handler and the handler this sink, so
    // a strong reference back would keep the node, and with it the gate's tracker, alive.
    {
        let runtime = Arc::downgrade(&runtime);
        resume_events.set(Arc::new(move |event| {
            let Some(runtime) = runtime.upgrade() else {
                return;
            };
            match event {
                ResumeEvent::Progress(progress) => runtime.link.resume_progress_with_id(
                    progress.link_id,
                    progress.name,
                    progress.progress,
                ),
                ResumeEvent::Linked(resumed) => {
                    runtime.link.resume_ended_with_id(&resumed.link_id);
                    (runtime.wake)();
                    runtime.node.announce_devices_changed();
                }
                ResumeEvent::Ended {
                    link_id: Some(link_id),
                } => runtime.link.resume_ended_with_id(&link_id),
                ResumeEvent::Ended { link_id: None } => {}
            }
        }));
    }
    // Install the listener only after commands can read this node. Re-emit the current connections
    // so entries accepted before the listener was installed are visible to already-mounted views.
    connection_commands::forward_changes(node.connections(), &devices_app);
    // Cleared on every way out, an aborted drain included: a runtime left in the registry holds
    // the node, and with it the gate's tracker, so the drain would end as stuck.
    let registered = ClearOnDrop(registry);
    finish_pending_links(&replica, &presence_keys, vault).await;
    // `notify` (the gate's shared commit signal) wakes at most one waiter
    // per commit, so it gets exactly one consumer here; fanning that out to
    // presence (which also wants to know about a local commit, e.g. a
    // device-list change this session just issued) goes through the
    // `watch` channel instead.
    let notify_loop = async {
        loop {
            notify.notified().await;
            node.local_changed();
            changed_tx.send_modify(|n| *n = n.wrapping_add(1));
        }
    };
    let presence_loop = crate::sync::presence_loop::run(
        &node,
        &replica,
        &presence_keys,
        vault,
        nostr_rx,
        changed_rx,
        &wakeups,
    );
    // iroh does not see Android's network changes by itself (research R5).
    let network_loop = async {
        loop {
            wakeups.network.notified().await;
            node.network_change().await;
        }
    };
    let reconnect_loop = async {
        let mut tick = tokio::time::interval(RECONNECT_INTERVAL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut pace = ReconnectPace::default();
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                _ = reconnect_now.notified() => {}
            }
            pace.ready().await;
            crate::sync::reconnect_missing(&node, &replica);
        }
    };

    tokio::select! {
        biased;
        _ = token.cancelled() => {}
        _ = notify_loop => {}
        _ = presence_loop => {}
        _ = reconnect_loop => {}
        _ = network_loop => {}
        () = servers.run(&node) => {}
        () = served_loop => {}
    }
    runtime.cancel.cancel();
    drop(registered);
    drop(channels);
    node.shutdown().await;
}

/// Ends the channels between extensions (spec 057) when dropped.
struct ClearChannelsOnDrop(Option<Arc<ExtensionHost>>);

impl Drop for ClearChannelsOnDrop {
    fn drop(&mut self) {
        if let Some(host) = &self.0 {
            host.peers.clear();
        }
    }
}

/// Clears the registry when dropped.
struct ClearOnDrop(Option<Arc<SyncRegistry>>);

impl Drop for ClearOnDrop {
    fn drop(&mut self) {
        if let Some(registry) = &self.0 {
            registry.clear();
        }
    }
}

/// Finishes links this device began before it last stopped: a main device
/// publishes a list whose new device already confirmed, a new installation
/// drops its record once the list names it. Best-effort, and idempotent.
async fn finish_pending_links(replica: &Arc<Replica>, keys: &DeviceKeys, vault: [u8; 32]) {
    // Counted with the vault's close like the follow-ups in `applied_event_sink`: an aborted
    // drain drops this future, but not the blocking thread, which goes on writing. Skipped once
    // the close has started.
    let Ok(held) = replica.hold() else {
        return;
    };
    let (replica, keys) = (Arc::clone(replica), keys.clone());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let result = tokio::task::spawn_blocking(move || {
        // Moved in after the token, so they drop before it: the close waits until the database
        // reference is gone.
        let _held = held;
        let (replica, keys) = (replica, keys);
        crate::sync::link::host::finish_pending(&replica, &keys, vault, now)?;
        crate::sync::link::join::finish_pending(&replica, now)?;
        crate::sync::admission::sweep_now(&replica, u64::try_from(now).unwrap_or(0))?;
        Ok::<_, haex_crdt::Error>(())
    })
    .await;
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => log::warn!("sync: finishing pending links failed: {error}"),
        Err(error) => log::warn!("sync: finishing pending links did not run: {error}"),
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
