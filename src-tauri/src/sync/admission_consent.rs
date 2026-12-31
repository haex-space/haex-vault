//! The requests of copies to join the vault in the register of [`crate::consent`] (spec 126 T020).
//!
//! Unlike other questions these are stored, and wait for days. The register follows what a main
//! device has open: [`AdmissionQuestions::reconcile`] after every change.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::{watch, Notify};
use tokio_util::sync::CancellationToken;

use super::{decide, load_open, settled, OpenRequest};
use crate::consent::{self, Asker, ConsentKind, Effect, Facts, Lasts, OpenTicket};
use crate::locks::lock_or_recover;
use crate::sync::device_list;
use crate::sync::keys::{self, DeviceKeys};
use crate::sync::replica::Replica;

/// The id a request has in the register.
fn id_of(device: &[u8; 32]) -> String {
    format!("admission:{}", keys::hex(device))
}

pub(crate) struct AdmissionQuestions {
    replica: Arc<Replica>,
    own: DeviceKeys,
    /// Tells the session, presence and the view that a decision was stored.
    decided: Arc<dyn Fn() + Send + Sync>,
    /// Each with the name it was asked under.
    open: Mutex<HashMap<[u8; 32], (String, OpenTicket)>>,
}

impl AdmissionQuestions {
    pub(crate) fn new(
        replica: Arc<Replica>,
        own: DeviceKeys,
        decided: Arc<dyn Fn() + Send + Sync>,
    ) -> Arc<Self> {
        Arc::new(Self {
            replica,
            own,
            decided,
            open: Mutex::new(HashMap::new()),
        })
    }

    /// Enters what is new and closes what is gone. Blocks on the database.
    pub(crate) fn reconcile(self: &Arc<Self>) {
        // Held over the read, so that an older read does not overwrite a newer one.
        let mut open = lock_or_recover(&self.open);
        let requests = match self.requests() {
            Ok(requests) => requests,
            Err(error) => {
                log::warn!("sync: reading the admission requests failed: {error}");
                return;
            }
        };
        // A request stored anew under another name is asked anew.
        open.retain(|device, (name, _)| {
            requests
                .iter()
                .any(|r| r.device == *device && r.name == *name)
        });
        for request in requests {
            open.entry(request.device)
                .or_insert_with(|| (request.name.clone(), self.enter(&request)));
        }
    }

    /// The requests this device may decide: none unless it is a main device.
    fn requests(&self) -> haex_crdt::Result<Vec<OpenRequest>> {
        self.replica.db().write(|tx| {
            let Some(vault) = keys::vault_pubkey(tx)? else {
                return Ok(Vec::new());
            };
            let valid = device_list::valid_lists(&device_list::load_all(tx)?, &vault);
            match device_list::effective(&valid) {
                Some(list) if list.list.is_main(&self.own.device_pubkey) => {
                    load_open(tx, &settled(list))
                }
                _ => Ok(Vec::new()),
            }
        })
    }

    fn enter(self: &Arc<Self>, request: &OpenRequest) -> OpenTicket {
        let mut facts = Facts::new(
            ConsentKind::DeviceAdmission,
            Asker::Claimed(request.name.clone()),
            Lasts::Always,
            // The device gets the whole vault.
            Effect::ForGood,
        );
        facts.target = Some(request.name.clone());
        let (questions, device) = (Arc::downgrade(self), request.device);
        consent::register().enter(
            &id_of(&device),
            facts,
            None,
            Box::new(move |admit| {
                let Some(questions) = questions.upgrade() else {
                    return false;
                };
                // Counted with the vault's close, as the write goes on beside it.
                let Ok(held) = questions.replica.hold() else {
                    return false;
                };
                // Writing blocks, and whoever decides may be on the async runtime.
                std::thread::spawn(move || {
                    let _held = held;
                    questions.store(device, admit);
                });
                true
            }),
        )
    }

    fn store(self: Arc<Self>, device: [u8; 32], admit: bool) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        match decide(&self.replica, &self.own, &device, admit, now) {
            Ok(_) => (self.decided)(),
            Err(error) => {
                log::warn!("sync: a decided admission was not stored: {error}");
                // The request still stands: ask again.
                lock_or_recover(&self.open).remove(&device);
            }
        }
        self.reconcile();
    }

    /// Reconciles at every change until the session ends, which closes the questions.
    pub(crate) async fn follow(
        self: Arc<Self>,
        devices: Arc<Notify>,
        mut changed: watch::Receiver<u64>,
        cancel: CancellationToken,
    ) {
        loop {
            // Counted with the vault's close; nothing is read once it has started.
            let Ok(held) = self.replica.hold() else {
                break;
            };
            let questions = Arc::clone(&self);
            let read = tokio::task::spawn_blocking(move || {
                // Declared after the token, so it goes before it.
                let _held = held;
                let questions = questions;
                questions.reconcile();
            });
            if let Err(error) = read.await {
                log::warn!("sync: following the admission requests failed: {error}");
            }
            tokio::select! {
                () = cancel.cancelled() => break,
                () = devices.notified() => {}
                result = changed.changed() => if result.is_err() {
                    break;
                },
            }
        }
        lock_or_recover(&self.open).clear();
    }
}

#[cfg(test)]
#[path = "admission_consent_tests.rs"]
mod tests;
