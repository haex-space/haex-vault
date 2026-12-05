//! The relay: the store-and-forward place the sealed messages pass through (contracts/seams.md).
//! The production adapter over `nostr-sdk` is not part of spec 114; tests use
//! `testing::InMemoryRelay`.

use async_trait::async_trait;
use tokio::sync::mpsc;

use super::seal::PeerKey;

/// A sealed message the relay hands over. The sender is known only after the seal is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivered {
    pub sealed: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RelayError {
    #[error("the relay cannot be reached")]
    Offline,
}

/// What a party reads from the relay: first what was stored since the time it asked for, then what
/// arrives.
pub struct Subscription {
    rx: mpsc::UnboundedReceiver<Delivered>,
}

impl Subscription {
    pub fn new(rx: mpsc::UnboundedReceiver<Delivered>) -> Self {
        Self { rx }
    }

    /// The next message, or `None` when the relay closed the subscription.
    pub async fn next(&mut self) -> Option<Delivered> {
        self.rx.recv().await
    }

    /// A message that is already here, without waiting.
    pub fn try_next(&mut self) -> Option<Delivered> {
        self.rx.try_recv().ok()
    }
}

#[async_trait]
pub trait Relay: Send + Sync {
    /// Hands a sealed message to the relay for `to`. `Ok` means the relay took it, not that the
    /// recipient has it.
    async fn publish(&self, to: &PeerKey, sealed: Vec<u8>) -> Result<(), RelayError>;

    /// Everything stored for `me` since `since_ms`, then what arrives.
    async fn subscribe(&self, me: &PeerKey, since_ms: i64) -> Result<Subscription, RelayError>;
}
