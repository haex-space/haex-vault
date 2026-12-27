//! Who may act on an interrupted copy (spec 125 US4): "Fortsetzen", "Verwerfen" and the sweep of the
//! expired ones read its row first and act on it later, so each takes the copy for itself meanwhile.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use super::TransferManager;
use crate::locks::lock_or_recover;

/// The ids that are taken.
pub(super) type Ids = Arc<Mutex<HashSet<String>>>;

/// An interrupted copy taken for one action; it is free again when this goes.
pub struct Reserved {
    ids: Ids,
    id: String,
}

impl Drop for Reserved {
    fn drop(&mut self) {
        lock_or_recover(&self.ids).remove(&self.id);
    }
}

impl TransferManager {
    /// Takes the copy `id`, unless it runs or something else has it. To go on with it, hold it until
    /// [`TransferManager::go_on`] has started: from then on it runs.
    pub fn reserve(&self, id: &str) -> Option<Reserved> {
        let known = self.known();
        if known.contains_key(id) || !lock_or_recover(&self.reserved).insert(id.to_owned()) {
            return None;
        }
        Some(Reserved {
            ids: self.reserved.clone(),
            id: id.to_owned(),
        })
    }
}
