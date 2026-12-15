//! The code's rendezvous (spec 024, research R11): the Nostr-Relay subscription on which the new
//! installation's meetings arrive, read by the main device's link task ([`super::host_task`]).

use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use futures::{FutureExt, Stream, StreamExt};
use nostr::event::Kind;
use nostr::filter::Filter;
use nostr_sdk::client::{Client, ClientNotification};

use crate::sync::link::address_classes::AddressClasses;
use crate::sync::link::code::LinkCode;
use crate::sync::link::error::LinkError;
use crate::sync::link::host_task::now_ms;
use crate::sync::link::meeting;
use crate::sync::registry::SyncRuntime;

/// How long the relays get to connect before the wait goes on without them.
const RELAY_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The gift-wrap kind of a meeting (contracts/nostr-events.md).
const GIFT_WRAP_KIND: Kind = Kind::Custom(21059);

/// The code's rendezvous: where the new installation's meetings arrive.
pub(super) struct Rendezvous {
    client: Client,
    notifications: Pin<Box<dyn Stream<Item = ClientNotification> + Send>>,
    rv_sk: nostr::key::SecretKey,
}

impl Rendezvous {
    pub(super) async fn open(
        runtime: &Arc<SyncRuntime>,
        code: &LinkCode,
    ) -> Result<Self, LinkError> {
        let (rv_sk, rv_pk) = code
            .rendezvous_keys()
            .map_err(|e| LinkError::List(e.to_string()))?;
        crate::sync::presence::ensure_crypto_provider();
        let client = Client::new();
        for url in &runtime.nostr_relays {
            if let Err(error) = client.add_relay(url.as_str()).await {
                log::warn!("sync: link relay {url} is not a valid URL: {error}");
            }
        }
        client.connect().and_wait(RELAY_CONNECT_TIMEOUT).await;
        let notifications = client.notifications();
        client
            .subscribe(Filter::new().kind(GIFT_WRAP_KIND).pubkey(rv_pk))
            .await
            .map_err(|e| LinkError::List(e.to_string()))?;
        Ok(Self {
            client,
            notifications,
            rv_sk,
        })
    }

    /// Where the new installation can be reached, from a received event; `None` for anything else.
    fn meeting(&self, notification: ClientNotification) -> Option<iroh::EndpointAddr> {
        let ClientNotification::Event { event, .. } = notification else {
            return None;
        };
        let (_device, seen) = meeting::open(&event, &self.rv_sk).ok()?;
        if !seen.is_fresh(now_ms()) {
            return None;
        }
        let addr = seen.endpoint_addr().ok()?;
        let offered = AddressClasses::of(addr.ip_addrs());
        log::info!(
            "sync: link meeting with {} direct addresses ({}), relay: {}",
            offered.total(),
            offered.describe(),
            addr.relay_urls().next().is_some()
        );
        Some(addr)
    }

    /// Waits for the first fresh meeting, until the code expires.
    pub(super) async fn first(&mut self, expires_at: u64) -> Result<iroh::EndpointAddr, LinkError> {
        let remaining = Duration::from_millis(expires_at.saturating_sub(now_ms()));
        let found = tokio::time::timeout(remaining, async {
            while let Some(notification) = self.notifications.next().await {
                if let Some(addr) = self.meeting(notification) {
                    return Some(addr);
                }
            }
            None
        })
        .await;
        match found {
            Ok(Some(addr)) => Ok(addr),
            _ => Err(LinkError::TimedOut),
        }
    }

    /// The newest meeting that arrived since the last look, without waiting.
    pub(super) fn latest(&mut self) -> Option<iroh::EndpointAddr> {
        let mut newest = None;
        while let Some(Some(notification)) = self.notifications.next().now_or_never() {
            if let Some(addr) = self.meeting(notification) {
                newest = Some(addr);
            }
        }
        newest
    }

    pub(super) async fn close(self) {
        self.client.shutdown().await;
    }
}
