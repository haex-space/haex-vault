//! Unloading development versions, for the command and for "Daten auf diesem Gerät" (spec 112 T033).
//!
//! Deleting only the registration rows would leave the tables of a development version without a
//! registration and its frames running, so the page's deletion of the kind unloads every
//! development version first, the way the command of the developer window does.

use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::error::Result;
use crate::extensions::dev;
use crate::extensions::host::ExtensionHost;
use crate::extensions::registry::lifecycle::reconcile;
use crate::local_data::owner::Owner;
use crate::locks::lock_or_recover;
use crate::passwords::clock::unix_millis;
use crate::vault_gate::VaultDb;

/// Drops one development version and ends everything of it that runs in this session. The id is the
/// same when the project loads again, so no decision of this session carries over. Blocking.
pub fn unload_and_release(
    db: &VaultDb,
    host: &ExtensionHost,
    device: Uuid,
    id: Uuid,
) -> Result<()> {
    // Ends its backend calls first and drops what they compiled.
    host.backend_change(id, || dev::unload(db, id))?;
    release(db, host, device, id)
}

fn release(db: &VaultDb, host: &ExtensionHost, device: Uuid, id: Uuid) -> Result<()> {
    host.permissions.forget_extension(id);
    host.fs.watches.end_all(id);
    host.notifications.close_all(id);
    host.mail_watches.end_all(id);
    host.shells.end_all(id);
    host.sockets.end_extension(id);
    host.peers.end_all(id);
    reconcile(db, host, device, unix_millis(std::time::SystemTime::now())).map(drop)
}

/// Runs `change` with the backend calls of every id in `ids` ended and none starting. The ids
/// must be distinct: a second change of one extension would wait for the first.
fn drained<R>(host: &ExtensionHost, ids: &[Uuid], change: impl FnOnce() -> R) -> R {
    match ids.split_first() {
        None => change(),
        Some((id, rest)) => host.backend_change(*id, || drained(host, rest, change)),
    }
}

/// The owner of the kind `dev-extensions`: `before` unloads every registered project and removes its
/// tables. Generic row deletion is skipped because a project may be registered again after unloading.
pub struct DevExtensionsOwner {
    pub db: VaultDb,
    pub host: Arc<ExtensionHost>,
    pub device: Uuid,
    /// Told the ids that were unloaded, once the deletion is over.
    pub changed: Arc<dyn Fn(Vec<String>) + Send + Sync>,
    unloaded: Mutex<Vec<String>>,
}

impl DevExtensionsOwner {
    pub fn new(
        db: VaultDb,
        host: Arc<ExtensionHost>,
        device: Uuid,
        changed: Arc<dyn Fn(Vec<String>) + Send + Sync>,
    ) -> Self {
        Self {
            db,
            host,
            device,
            changed,
            unloaded: Mutex::new(Vec::new()),
        }
    }
}

impl Owner for DevExtensionsOwner {
    fn clears_tables(&self) -> bool {
        true
    }

    fn before(&self) -> Result<()> {
        // Their backend calls end before anything is deleted and none starts until it is over.
        // A refusal has cancelled those calls too, and changes nothing else.
        let registered = dev::registered_ids(&self.db)?;
        let unloaded = drained(&self.host, &registered, || {
            dev::unload_all_if_no_protected_data(&self.db)
        })?;
        lock_or_recover(&self.unloaded).extend(unloaded.iter().map(Uuid::to_string));
        for id in &unloaded {
            self.host.permissions.forget_extension(*id);
            self.host.fs.watches.end_all(*id);
            self.host.notifications.close_all(*id);
            self.host.mail_watches.end_all(*id);
            self.host.shells.end_all(*id);
            self.host.sockets.end_extension(*id);
            self.host.peers.end_all(*id);
        }
        if !unloaded.is_empty() {
            reconcile(
                &self.db,
                &self.host,
                self.device,
                unix_millis(std::time::SystemTime::now()),
            )
            .map(drop)?;
        }
        Ok(())
    }

    fn after(&self) {
        let ids = std::mem::take(&mut *lock_or_recover(&self.unloaded));
        if !ids.is_empty() {
            (self.changed)(ids);
        }
    }
}

#[cfg(test)]
#[path = "dev_clear_tests.rs"]
mod tests;
