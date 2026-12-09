//! What the endpoint knows about other devices: live sessions, flagged problems, candidates and presence addresses.

use super::devices::{flag, notify_devices_changed};
use super::{SyncNode, MAX_CANDIDATES};
use crate::sync::problems::Problem;
use crate::sync::wire::ErrorCode;
use iroh::EndpointAddr;
use std::sync::Arc;

impl SyncNode {
    /// Sets what runs when a device's problem appears or goes away.
    pub fn on_devices_changed(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        let mut slot = self
            .inner
            .devices_changed
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *slot = Some(hook);
    }

    /// Sets what runs after a live session ended. A device that restarted is refused as a
    /// duplicate until this side notices the old session is gone (the connection's idle time);
    /// dialing right then, instead of on the next reconnect tick, brings it back at once.
    pub fn on_session_ended(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        let mut slot = self
            .inner
            .session_ended
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *slot = Some(hook);
    }

    /// Halts sync with `device` on evidence of `problem` (FR-029, FR-030):
    /// records it, and for a duplicate also holds the device back and ends
    /// its live session, since the real one cannot be told from the copy.
    pub async fn flag(&self, device: [u8; 32], problem: Problem) {
        flag(&self.inner, device, problem).await;
    }

    /// Lets go of a device that was removed from the vault (FR-027): ends
    /// its live session and forgets where it could be reached, so nothing
    /// dials it again. A connection it opens later fails the handshake.
    pub fn forget(&self, device: [u8; 32], endpoint_id: [u8; 32]) {
        let live = self
            .inner
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&device);
        if let Some(live) = live {
            live.close(ErrorCode::Rejected.as_u32().into(), b"removed");
        }
        if let Ok(id) = iroh::EndpointId::from_bytes(&endpoint_id) {
            self.inner.lookup.remove_endpoint_info(id);
        }
    }

    /// Tells the interface the device list or a device's state changed,
    /// for changes made outside the node (a link that just published).
    pub fn announce_devices_changed(&self) {
        notify_devices_changed(&self.inner);
    }

    /// Devices with a live session.
    pub fn connected(&self) -> Vec<[u8; 32]> {
        let peers = self.inner.peers.lock().unwrap_or_else(|e| e.into_inner());
        peers
            .iter()
            .filter(|(_, connection)| connection.close_reason().is_none())
            .map(|(device, _)| *device)
            .collect()
    }

    /// Records a device's address from presence (spec 024, FR-007), so
    /// dialing it later can find it. Does not dial by itself; reconnect
    /// (FR-010) decides when to.
    pub async fn note_presence(&self, addr: EndpointAddr) {
        self.inner.lookup.add_endpoint_info(addr);
    }

    /// Keeps the address of a device that is not on this device's list but
    /// announced a newer list (a copy of a main device enrolled itself, FR-007),
    /// for one dial that fetches the list. `false` when too many wait already.
    pub fn note_candidate(&self, device: [u8; 32], addr: EndpointAddr) -> bool {
        let mut candidates = self
            .inner
            .candidates
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if candidates.len() >= MAX_CANDIDATES && !candidates.contains_key(&device) {
            return false;
        }
        self.inner.lookup.add_endpoint_info(addr.clone());
        candidates.insert(device, addr);
        true
    }

    /// The candidates to dial now; each is dialed once per announcement.
    pub fn take_candidates(&self) -> Vec<EndpointAddr> {
        let mut candidates = self
            .inner
            .candidates
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        candidates.drain().map(|(_, addr)| addr).collect()
    }
}
