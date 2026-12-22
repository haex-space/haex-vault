//! The open connections of all extensions (spec 123 data-model.md §SocketConnection, research R7
//! and R8): one entry per handle, from the start of the handshake until the connection is over.
//! An entry knows its owner, the frame; a call from another frame, another extension or about a
//! closed handle finds nothing, and the answer is the same for each of them (FR-009).
//!
//! Every way a connection can end ends it the same way: [`Shared::end`] closes the gate through
//! which its events go out, so no event of the handle reaches a frame after it returns, asks the
//! peer for a close and cancels a handshake that is still running.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::limits::{Timing, CLOSE_WAIT, PER_EXTENSION, PER_HOST};
use crate::extensions::error::BridgeError;
use crate::extensions::flow::Flow;
use crate::extensions::host::ExtensionHost;
use crate::extensions::permissions::{Action, Decision, Permission, WebRequest};
use crate::extensions::web::decide;
use crate::extensions::web_address::grants_of;
use crate::net_class::AddressClass;
use crate::vault_gate::VaultDb;

/// The close code of a connection the host ends: "going away" (RFC 6455 7.4.1).
const GOING_AWAY: u16 = 1001;

/// What a connection's two tasks and its registry entry share.
pub(super) struct Shared {
    /// The connection is to close: the extension asked, or an end event came. A handshake still
    /// running is dropped.
    pub closing: CancellationToken,
    /// The reader is finished: nothing is read from the connection any more.
    pub done: CancellationToken,
    /// The writer is finished: it sent what was queued and the close frame, or gave up.
    pub writer_done: CancellationToken,
    /// Application data must be discarded because the socket's grant was withdrawn.
    pub discard_buffered: CancellationToken,
    /// A write failed: the connection is lost, whether or not the reader is waiting for room.
    pub broken: CancellationToken,
    /// What the close frame carries; the first one wins.
    close_with: Mutex<Option<(u16, String)>>,
    /// One deadline shared by the writer's drain and the reader's wait for the peer.
    pub(crate) close_deadline: Mutex<Option<tokio::time::Instant>>,
    /// Whether events of the handle still go out. Closed by [`Shared::end`], under the same lock
    /// an event takes while it is sent.
    live: Mutex<bool>,
}

impl Shared {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            closing: CancellationToken::new(),
            done: CancellationToken::new(),
            writer_done: CancellationToken::new(),
            discard_buffered: CancellationToken::new(),
            broken: CancellationToken::new(),
            close_with: Mutex::new(None),
            close_deadline: Mutex::new(None),
            live: Mutex::new(true),
        })
    }

    /// The extension closes the connection: the peer is asked for a close and the answer reaches
    /// the frame as `web:socket-close`.
    pub fn request_close(&self, code: u16, reason: String) {
        {
            let mut close_with = self
                .close_with
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let first = close_with.is_none();
            close_with.get_or_insert((code, reason));
            if first {
                *self
                    .close_deadline
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) =
                    Some(tokio::time::Instant::now() + CLOSE_WAIT);
            }
        }
        self.closing.cancel();
    }

    /// The connection ends without telling its frame (the frame, the extension, the grant or the
    /// vault is gone): events stop at once, the peer is asked for a close.
    fn end(&self, discard_buffered: bool) {
        *self.live.lock().unwrap_or_else(PoisonError::into_inner) = false;
        if discard_buffered {
            self.discard_buffered.cancel();
        }
        self.request_close(GOING_AWAY, String::new());
    }

    /// The code and reason of the close frame to send.
    pub fn close_frame(&self) -> (u16, String) {
        self.close_with
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or((1000, String::new()))
    }

    /// Whether the connection was ended by one of the end events: no more events.
    pub fn is_live(&self) -> bool {
        *self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `send` if events of the handle still go out; [`Shared::end`] waits for one that is
    /// running, so none starts after it returned.
    pub fn emit_if_live(&self, send: impl FnOnce()) -> bool {
        let live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if *live {
            send();
        }
        *live
    }
}

/// One connection in the registry.
struct Entry {
    handle: String,
    extension_id: Uuid,
    frame: String,
    shared: Arc<Shared>,
    flow: Arc<Flow>,
    /// The address as the extension gave it, before anything was resolved.
    requested: WebRequest,
    /// The address the connection reached, with the class of the address (set once open).
    connected: Option<WebRequest>,
    /// Messages to send (set once open).
    outgoing: Option<mpsc::Sender<Message>>,
}

impl Entry {
    /// The requests a grant must cover for the connection to stay: the address it reached, or
    /// while it opens the address it asked for, whatever class that turns out to have.
    fn covering_requests(&self) -> Vec<WebRequest> {
        match &self.connected {
            Some(connected) => vec![connected.clone()],
            None => [
                AddressClass::Public,
                AddressClass::Loopback,
                AddressClass::LocalNetwork,
            ]
            .into_iter()
            .map(|class| self.requested.with_class(class))
            .collect(),
        }
    }
}

/// Whose connections an end event took: what a call that began before it must not outlive.
enum Scope {
    Frame(String),
    Extension(Uuid),
    All,
}

/// How many end events are remembered; a call older than that is refused to be safe.
const END_LOG: usize = 256;

/// The end events so far, numbered. A call notes the number when it starts; [`SocketState::begin`]
/// refuses it when an end event of its frame, its extension or the app happened since, so a call
/// that was already running when its owner went away cannot register a connection afterwards.
#[derive(Default)]
struct Ends {
    count: u64,
    recent: VecDeque<(u64, Scope)>,
}

impl Ends {
    fn push(&mut self, scope: Scope) {
        self.count += 1;
        if self.recent.len() == END_LOG {
            self.recent.pop_front();
        }
        self.recent.push_back((self.count, scope));
    }

    fn touched(&self, seen: u64, extension_id: Uuid, frame: &str) -> bool {
        if seen == self.count {
            return false;
        }
        if self.recent.front().is_none_or(|(n, _)| *n > seen + 1) {
            return true;
        }
        self.recent
            .iter()
            .filter(|(n, _)| *n > seen)
            .any(|(_, scope)| match scope {
                Scope::Frame(f) => f == frame,
                Scope::Extension(id) => *id == extension_id,
                Scope::All => true,
            })
    }
}

#[derive(Default)]
struct Registry {
    entries: Mutex<HashMap<String, Entry>>,
    /// Locked after `entries`, never before.
    ends: Mutex<Ends>,
    /// Counts the sweeps for withdrawn grants; see [`SocketState::revision`].
    revision: AtomicU64,
    /// The idle times new connections run with.
    timing: Mutex<Timing>,
}

/// The open connections, kept by [`ExtensionHost`] next to the shells.
#[derive(Default, Clone)]
pub struct SocketState {
    registry: Arc<Registry>,
}

/// What a call about a handle may use of its connection.
pub(super) struct Found {
    pub shared: Arc<Shared>,
    pub flow: Arc<Flow>,
    pub outgoing: mpsc::Sender<Message>,
}

/// Why [`SocketState::begin`] registered nothing.
#[derive(Debug)]
pub(super) enum Refused {
    /// The extension or the app has as many connections as it may.
    Limit,
    /// The frame, the extension or the app went away since the call began.
    Ended,
}

/// A connection whose handshake is running: counted and registered, so an end event reaches it,
/// but no handle was given out. Dropping it before [`Opening::open`] removes it.
pub(super) struct Opening {
    registry: Arc<Registry>,
    pub handle: String,
    pub shared: Arc<Shared>,
    pub flow: Arc<Flow>,
    committed: bool,
}

impl Registry {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SocketState {
    /// The idle times new connections run with.
    pub(super) fn timing(&self) -> Timing {
        *self
            .registry
            .timing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Shortens the idle times of the connections that open from now on (the tests do).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn set_timing(&self, timing: Timing) {
        *self
            .registry
            .timing
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = timing;
    }

    /// The number of end events so far: a call notes it when it starts and hands it to
    /// [`SocketState::begin`].
    pub(super) fn epoch(&self) -> u64 {
        self.registry
            .ends
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .count
    }

    /// How many sweeps for withdrawn grants began. A connection that read the grants after
    /// noting this number only opens while it is unchanged ([`Opening::open`]): a withdrawal
    /// that came in between ends it, since a sweep cannot see a connection still opening by the
    /// address it reached.
    pub(super) fn revision(&self) -> u64 {
        self.registry.revision.load(Ordering::SeqCst)
    }

    /// Registers a connection of `extension_id`'s `frame` that is about to handshake; `epoch` is
    /// what [`SocketState::epoch`] said when the call began. Refused when the extension or the
    /// app is at its limit, or when the frame, the extension or the app was ended since the call
    /// began; the open connections are left alone.
    pub(super) fn begin(
        &self,
        epoch: u64,
        extension_id: Uuid,
        frame: &str,
        requested: WebRequest,
    ) -> Result<Opening, Refused> {
        let mut entries = self.registry.lock();
        if self
            .registry
            .ends
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .touched(epoch, extension_id, frame)
        {
            return Err(Refused::Ended);
        }
        let own = entries
            .values()
            .filter(|e| e.extension_id == extension_id)
            .count();
        if own >= PER_EXTENSION || entries.len() >= PER_HOST {
            return Err(Refused::Limit);
        }
        let handle = Uuid::new_v4().simple().to_string();
        let (shared, flow) = (Shared::new(), Arc::new(super::flow()));
        entries.insert(
            handle.clone(),
            Entry {
                handle: handle.clone(),
                extension_id,
                frame: frame.to_owned(),
                shared: Arc::clone(&shared),
                flow: Arc::clone(&flow),
                requested,
                connected: None,
                outgoing: None,
            },
        );
        Ok(Opening {
            registry: Arc::clone(&self.registry),
            handle,
            shared,
            flow,
            committed: false,
        })
    }

    /// The connection `handle` of `frame`; nothing for another frame's, another extension's, a
    /// closed or a not yet open handle, with no way to tell which.
    pub(super) fn get(&self, extension_id: Uuid, frame: &str, handle: &str) -> Option<Found> {
        let entries = self.registry.lock();
        let entry = entries.get(handle)?;
        if entry.extension_id != extension_id || entry.frame != frame {
            return None;
        }
        Some(Found {
            shared: Arc::clone(&entry.shared),
            flow: Arc::clone(&entry.flow),
            outgoing: entry.outgoing.clone()?,
        })
    }

    /// The connection is over (the reader finished): its handle is gone.
    pub(super) fn finish(&self, handle: &str) {
        self.registry.lock().remove(handle);
    }

    fn end_where(
        &self,
        scope: Option<Scope>,
        discard_buffered: bool,
        ends: impl Fn(&Entry) -> bool,
    ) {
        let ended: Vec<Entry> = {
            let mut entries = self.registry.lock();
            if let Some(scope) = scope {
                self.registry
                    .ends
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(scope);
            }
            let handles: Vec<String> = entries
                .values()
                .filter(|entry| ends(entry))
                .map(|entry| entry.handle.clone())
                .collect();
            handles
                .iter()
                .filter_map(|handle| entries.remove(handle))
                .collect()
        };
        for entry in ended {
            entry.shared.end(discard_buffered);
        }
    }

    /// The frame closed or loaded a new page.
    pub fn end_frame(&self, frame: &str) {
        self.end_where(Some(Scope::Frame(frame.to_owned())), false, |entry| {
            entry.frame == frame
        });
    }

    /// The extension was disabled, removed or unloaded.
    pub fn end_extension(&self, extension_id: Uuid) {
        self.end_where(Some(Scope::Extension(extension_id)), false, |entry| {
            entry.extension_id == extension_id
        });
    }

    /// The vault closes.
    pub fn end_all(&self) {
        self.end_where(Some(Scope::All), false, |_| true);
    }

    /// Ends the connections whose `connect` grant is gone: each one's address is checked again
    /// against the extension's grants on this device. A connection still opening has no address
    /// reached yet and stays as long as a grant covers the address it asked for in any class;
    /// when it opens, the grant is checked for the address it reached, and a sweep that came in
    /// between ends it ([`SocketState::revision`]). When the grants of an extension cannot be
    /// read its connections end: with no way to tell, they must not stay open.
    pub fn end_revoked(&self, db: &VaultDb, host: &ExtensionHost, device: Uuid) {
        self.end_revoked_with(device, |extension_id| {
            grants_of(db, host, extension_id, device)
        });
    }

    /// [`SocketState::end_revoked`] with the way the grants of an extension are read given.
    pub(super) fn end_revoked_with(
        &self,
        device: Uuid,
        grants_of: impl Fn(Uuid) -> Result<Vec<Permission>, BridgeError>,
    ) {
        self.registry.revision.fetch_add(1, Ordering::SeqCst);
        let open: Vec<(Uuid, String, Vec<WebRequest>)> = self
            .registry
            .lock()
            .values()
            .map(|e| (e.extension_id, e.handle.clone(), e.covering_requests()))
            .collect();
        let mut revoked = HashSet::new();
        for extension_id in open.iter().map(|(id, _, _)| *id).collect::<HashSet<_>>() {
            let grants = grants_of(extension_id).ok();
            for (_, handle, requests) in open.iter().filter(|(id, _, _)| *id == extension_id) {
                let allowed = grants.as_ref().is_some_and(|grants| {
                    requests
                        .iter()
                        .any(|r| decide(grants, device, &Action::Connect, r) == Decision::Allow)
                });
                if !allowed {
                    revoked.insert(handle.clone());
                }
            }
        }
        self.end_where(None, true, |entry| revoked.contains(&entry.handle));
    }

    /// How many connections `extension_id` has, opening ones included.
    pub fn count_of(&self, extension_id: Uuid) -> usize {
        self.registry
            .lock()
            .values()
            .filter(|e| e.extension_id == extension_id)
            .count()
    }
}

impl Opening {
    /// The handshake is done: the connection is open under its handle, which `address` (with the
    /// class of the address reached) and `outgoing` complete. `false` when an end event removed
    /// the entry meanwhile, or when a sweep for withdrawn grants began after `revision` was
    /// noted, before the grants the caller checked were read.
    pub(super) fn open(
        mut self,
        revision: u64,
        address: WebRequest,
        outgoing: mpsc::Sender<Message>,
    ) -> bool {
        let mut entries = self.registry.lock();
        if self.registry.revision.load(Ordering::SeqCst) != revision {
            return false;
        }
        let Some(entry) = entries.get_mut(&self.handle) else {
            return false;
        };
        entry.connected = Some(address);
        entry.outgoing = Some(outgoing);
        self.committed = true;
        true
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        if !self.committed {
            self.registry.lock().remove(&self.handle);
        }
    }
}
