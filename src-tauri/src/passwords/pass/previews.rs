//! The passes read from files and waiting for the user's choice (spec 092, FR-031, FR-035): held in
//! memory only, so a file is not written anywhere, and dropped when the dialog saves or cancels.
//! At most a few are kept; a new one pushes the oldest out.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use super::pkpass::ParsedPass;

use crate::locks::lock_or_recover;

/// How many files may wait at once: a dialog handles several files one by one.
const CAPACITY: usize = 16;

#[derive(Default)]
pub struct PassImportPreviews {
    slots: Mutex<VecDeque<(String, ParsedPass)>>,
}

impl PassImportPreviews {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Keeps a pass and returns the id the dialog uses for it.
    pub fn put(&self, pass: ParsedPass) -> String {
        let id = Uuid::new_v4().to_string();
        let mut slots = lock_or_recover(&self.slots);
        if slots.len() >= CAPACITY {
            slots.pop_front();
        }
        slots.push_back((id.clone(), pass));
        id
    }

    /// The pass behind an id, kept.
    pub fn get(&self, id: &str) -> Option<ParsedPass> {
        let slots = lock_or_recover(&self.slots);
        slots
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, p)| p.clone())
    }

    /// Takes the pass behind an id out, so that one save has it and a second one at the same time
    /// finds nothing. A save that fails gives it back with [`Self::release`].
    pub fn take(&self, id: &str) -> Option<ParsedPass> {
        let mut slots = lock_or_recover(&self.slots);
        let at = slots.iter().position(|(key, _)| key == id)?;
        slots.remove(at).map(|(_, pass)| pass)
    }

    /// Gives a pass taken with [`Self::take`] back under its id.
    pub fn release(&self, id: &str, pass: ParsedPass) {
        let mut slots = lock_or_recover(&self.slots);
        if slots.len() >= CAPACITY {
            slots.pop_front();
        }
        slots.push_back((id.to_owned(), pass));
    }

    /// Drops the pass behind an id.
    pub fn remove(&self, id: &str) {
        lock_or_recover(&self.slots).retain(|(key, _)| key != id);
    }

    pub fn len(&self) -> usize {
        lock_or_recover(&self.slots).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
#[path = "previews_tests.rs"]
mod tests;
