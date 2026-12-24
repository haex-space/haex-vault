//! The endpoint's relay set and home relay, and its reaction to address and network changes.

use super::SyncNode;
use crate::locks::lock_or_recover;
use iroh::{EndpointAddr, RelayConfig, RelayMode, RelayUrl};
use std::sync::Arc;

impl SyncNode {
    /// Brings the endpoint's relay set in line with `mode` (spec 024,
    /// FR-008: relay changes from the settings apply at runtime). Takes the
    /// same [`RelayMode`] as [`Self::bind`] (from
    /// [`crate::sync::servers::ServerConfig::relay_mode`]), so disabling every
    /// configured relay produces a relay-free endpoint instead of restoring
    /// the defaults.
    pub async fn apply_relays(&self, mode: &RelayMode) {
        let want = mode.relay_map().urls::<Vec<RelayUrl>>();
        let have = {
            let applied = lock_or_recover(&self.inner.applied_relays);
            applied.clone()
        };
        let (to_insert, to_remove) = crate::sync::servers::diff_relays(&have, &want);
        for url in &to_remove {
            self.inner.endpoint.remove_relay(url).await;
        }
        for url in &to_insert {
            self.inner
                .endpoint
                .insert_relay(url.clone(), Arc::new(RelayConfig::from(url.clone())))
                .await;
        }
        if !to_insert.is_empty() || !to_remove.is_empty() {
            let mut applied = lock_or_recover(&self.inner.applied_relays);
            *applied = want;
        }
    }

    /// How many iroh-Relays this endpoint uses now (for the diagnostic log of a link, spec 106).
    pub fn relay_count(&self) -> usize {
        lock_or_recover(&self.inner.applied_relays).len()
    }

    /// Sets the relays every sync dial names besides what its address says (spec 105).
    pub fn set_dial_relays(&self, relays: Vec<RelayUrl>) {
        *lock_or_recover(&self.inner.dial_relays) = relays;
    }

    /// The relay this endpoint is connected to as its home relay, if any (spec 105, research R4).
    pub fn home_relay(&self) -> Option<RelayUrl> {
        use iroh::Watcher;
        self.inner
            .endpoint
            .home_relay_status()
            .get()
            .into_iter()
            .find(|status| status.is_connected())
            .map(|status| status.url().clone())
    }

    /// This endpoint's address now and whenever it changes: the relay connects only some time
    /// after the session started (spec 043), and the others need it to reach a device behind a NAT.
    pub fn addr_changes(&self) -> impl futures::Stream<Item = EndpointAddr> + Send + 'static {
        use iroh::Watcher;
        self.inner.endpoint.watch_addr().stream()
    }

    /// Tells iroh the network may have changed, which it cannot see by itself on Android
    /// (spec 043, research R5); harmless when nothing changed.
    pub async fn network_change(&self) {
        self.inner.endpoint.network_change().await;
    }
}
