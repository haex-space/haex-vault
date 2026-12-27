//! Who this device is in the chat with contacts while a vault is open, and the signals between the
//! commands and the delivery service (spec 072 research R3).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::Notify;
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::locks::lock_or_recover;
use crate::sync::keys::{hex, DeviceKeys};

/// This device in the open vault.
#[derive(Clone, Debug)]
pub struct Me {
    pub vault: [u8; 32],
    pub vault_hex: String,
    pub keys: DeviceKeys,
    /// This device's `vault_device_uuid` (`inserted_by` of the rows it writes).
    pub device_uuid: String,
    /// This installation: the key of its ratchet rows (spec 095 research R9). A vault file copied
    /// to another installation keeps `device_uuid` but not this.
    pub installation: Uuid,
}

impl Me {
    pub fn new(vault: [u8; 32], keys: DeviceKeys, device_uuid: String, installation: Uuid) -> Self {
        Self {
            vault,
            vault_hex: hex(&vault),
            keys,
            device_uuid,
            installation,
        }
    }

    pub fn device_hex(&self) -> String {
        hex(&self.keys.device_pubkey)
    }

    pub fn receiver(&self) -> super::receive::Receiver<'_> {
        super::receive::Receiver {
            vault: &self.vault_hex,
            device_uuid: &self.device_uuid,
        }
    }
}

/// The running chat of the open vault.
#[derive(Debug)]
pub struct Session {
    pub me: Me,
    /// Something was queued: publish now instead of on the next tick.
    pub kick: Notify,
    /// The app came back or the network changed (spec 043): reconnect the Nostr-Relays.
    pub wake: Notify,
    /// Files of this device (US3): set once the vault's file store is ready.
    pub files: std::sync::OnceLock<Arc<super::files::transfers::ChatFiles>>,
}

impl Session {
    pub fn new(me: Me) -> Arc<Self> {
        Arc::new(Self {
            me,
            kick: Notify::new(),
            wake: Notify::new(),
            files: std::sync::OnceLock::new(),
        })
    }
}

/// The session of the open vault, for the commands (managed state, one per process).
#[derive(Debug, Default)]
pub struct PeerRegistry {
    session: Mutex<Option<Arc<Session>>>,
    /// The conversation each view shows while it is the active tab of a focused window (FR-023):
    /// view id → thread id.
    viewing: Mutex<HashMap<String, String>>,
}

impl PeerRegistry {
    pub fn set(&self, session: Option<Arc<Session>>) {
        *lock_or_recover(&self.session) = session;
    }

    /// Publishes `session` until the returned guard is dropped, so an aborted delivery takes it
    /// back too: its files hold a `VaultDb`, and a session left here would keep the gate's drain
    /// waiting until its limit.
    pub fn publish(self: &Arc<Self>, session: Arc<Session>) -> Published {
        self.set(Some(Arc::clone(&session)));
        Published {
            registry: Arc::clone(self),
            session,
        }
    }

    pub fn get(&self) -> Option<Arc<Session>> {
        lock_or_recover(&self.session).clone()
    }

    /// The session, or an error while the chat of the open vault has not started.
    pub fn require(&self) -> Result<Arc<Session>> {
        self.get().ok_or_else(|| HaexError::NotFound {
            name: "chat session".into(),
        })
    }

    /// `view` shows `thread_id` in a focused window, or nothing (`None`: closed, hidden, blurred).
    pub fn set_viewing(&self, view: String, thread_id: Option<String>) {
        let mut viewing = lock_or_recover(&self.viewing);
        match thread_id {
            Some(thread_id) => viewing.insert(view, thread_id),
            None => viewing.remove(&view),
        };
    }

    /// A webview reload invalidates its view ids, so none of its conversations remain visible.
    pub fn clear_viewing(&self) {
        lock_or_recover(&self.viewing).clear();
    }

    /// Whether a focused window shows `thread_id`: no notification for it then.
    pub fn is_viewing(&self, thread_id: &str) -> bool {
        lock_or_recover(&self.viewing)
            .values()
            .any(|viewed| viewed == thread_id)
    }

    /// Wakes the delivery after the app came back or the network changed.
    pub fn wake(&self) {
        if let Some(session) = self.get() {
            session.wake.notify_one();
        }
    }
}

/// Takes the published session back when dropped, unless another one replaced it.
pub struct Published {
    registry: Arc<PeerRegistry>,
    session: Arc<Session>,
}

impl Drop for Published {
    fn drop(&mut self) {
        let mut current = lock_or_recover(&self.registry.session);
        if current
            .as_ref()
            .is_some_and(|now| Arc::ptr_eq(now, &self.session))
        {
            *current = None;
        }
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
