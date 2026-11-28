//! The messages a person sent into a running turn (spec 072 US9, FR-095 to FR-097, FR-103).
//!
//! A turn has one inbox, found by its conversation, never one for the whole chat: turns of different
//! conversations each have their own. The window hands a message over with `chat_inject_message`; the
//! turn loop takes the entries after a stored tool round and before its next model call (`inject`). An
//! entry that was not taken when the turn ends is simply dropped with the inbox: the window keeps its
//! own copy until the host reports the entry stored, so the entry becomes a plain queue entry again
//! there and goes out as the next turn.
//!
//! The inbox is plain state; the lock that makes "take an entry" and "close the inbox" exclusive of
//! each other is the one of the turn registry that holds it (`TurnSlots`).

use std::collections::VecDeque;
use std::sync::Arc;

use uuid::Uuid;

use crate::adapters::types::Attachment;
use crate::files::PickedFile;

/// What reading the attachments of an entry gave: those the model can use, and the names of those it
/// cannot (unreadable, or a kind the model does not take), which the turn reports.
#[derive(Debug, Default)]
pub struct ReadAttachments {
    pub read: Vec<Attachment>,
    pub excluded: Vec<String>,
}

/// Reads the attachments of an entry when the turn takes it, never earlier (FR-092). Made by the
/// command, which has the app the files are reached through; the turn loop has none.
pub type AttachmentReader = Arc<dyn Fn(Vec<PickedFile>) -> ReadAttachments + Send + Sync>;

/// One message waiting for the turn.
#[derive(Clone)]
pub struct Entry {
    /// The idempotency key the window made when the entry was queued (FR-092); the user row is
    /// found by it (FR-098).
    pub key: Uuid,
    pub text: String,
    pub attachments: Vec<PickedFile>,
    pub reader: AttachmentReader,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry")
            .field("key", &self.key)
            .field("text", &self.text)
            .field("attachments", &self.attachments)
            .finish_non_exhaustive()
    }
}

/// What handing an entry to an inbox gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Push {
    /// The inbox holds the entry; the turn will store it or give it back by ending.
    Held,
    /// The inbox is closed: the turn is past the point where it takes entries.
    Closed,
}

/// The entries of one running turn, in the order they came.
#[derive(Debug)]
pub struct Inbox {
    open: bool,
    entries: VecDeque<Entry>,
}

impl Default for Inbox {
    fn default() -> Self {
        Self {
            open: true,
            entries: VecDeque::new(),
        }
    }
}

impl Inbox {
    /// Adds `entry`. An entry with a key the inbox already holds is not added twice (a retried
    /// call), and answers as held.
    pub fn push(&mut self, entry: Entry) -> Push {
        if !self.open {
            return Push::Closed;
        }
        if self.entries.iter().all(|held| held.key != entry.key) {
            self.entries.push_back(entry);
        }
        Push::Held
    }

    /// Takes every entry, in the order they came. The inbox stays open.
    pub fn take_all(&mut self) -> Vec<Entry> {
        self.entries.drain(..).collect()
    }

    /// Removes the entry with `key` if it is still here; `false` when it was taken already or was
    /// never held.
    pub fn withdraw(&mut self, key: Uuid) -> bool {
        match self.entries.iter().position(|entry| entry.key == key) {
            Some(at) => {
                self.entries.remove(at);
                true
            }
            None => false,
        }
    }

    /// Closes the inbox and drops what it holds: those entries were not taken, so they are not
    /// stored (FR-097).
    pub fn close(&mut self) {
        self.open = false;
        self.entries.clear();
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
#[path = "inbox_tests.rs"]
mod tests;
