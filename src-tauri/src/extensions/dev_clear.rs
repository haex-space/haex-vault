//! Unloading development versions, for the command and for "Daten auf diesem Gerät" (spec 112 T033).
//!
//! Deleting only the registration rows would leave the tables of a development version without a
//! registration and its frames running, so the page's deletion of the kind unloads every
//! development version first, the way the command of the developer window does.

use std::sync::{Arc, Mutex, PoisonError};

use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::extensions::dev;
use crate::extensions::host::ExtensionHost;
use crate::extensions::registry::lifecycle::reconcile;
use crate::local_data::owner::Owner;
use crate::passwords::clock::unix_millis;
use crate::storage::query::Query;
use crate::vault_gate::VaultDb;

/// Drops one development version and ends everything of it that runs in this session. The id is the
/// same when the project loads again, so no decision of this session carries over. Blocking.
pub fn unload_and_release(
    db: &VaultDb,
    host: &ExtensionHost,
    device: Uuid,
    id: Uuid,
) -> Result<()> {
    dev::unload(db, id)?;
    host.permissions.forget_extension(id);
    host.fs.watches.end_all(id);
    host.notifications.close_all(id);
    host.mail_watches.end_all(id);
    host.shells.end_all(id);
    host.peers.end_all(id);
    reconcile(db, host, device, unix_millis(std::time::SystemTime::now())).map(drop)
}

/// Every development version of this vault file, whatever device registered it.
fn registered(db: &VaultDb) -> Result<Vec<Uuid>> {
    let ids: Vec<String> = db.read_blocking(|q| {
        q.query_map("SELECT id FROM dev_extensions_no_sync", &[], |r| r.get(0))
    })?;
    Ok(ids
        .iter()
        .filter_map(|id| Uuid::parse_str(id).ok())
        .collect())
}

/// The owner of the kind `dev-extensions`: `before` unloads them all, so the rows that the generic
/// deletion removes afterwards are only what an unload left.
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
    fn before(&self) -> Result<()> {
        for id in registered(&self.db)? {
            match unload_and_release(&self.db, &self.host, self.device, id) {
                Ok(()) => self
                    .unloaded
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(id.to_string()),
                // Another unload took it first.
                Err(HaexError::ExtensionNotFound) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn after(&self) {
        let ids =
            std::mem::take(&mut *self.unloaded.lock().unwrap_or_else(PoisonError::into_inner));
        if !ids.is_empty() {
            (self.changed)(ids);
        }
    }
}
