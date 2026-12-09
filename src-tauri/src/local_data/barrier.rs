//! The write barrier of a kind during its deletion (spec 112 R4, T030).
//!
//! While a kind is being deleted its writers must not add rows or files: a row that appears between
//! the commit of the deletion and its recovery would make recovery restore a folder that was meant to
//! go. [`begin`] marks the kind as being deleted (a second deletion of it is refused as busy);
//! [`writers_allowed`] is what a writer of a kind that has both tables and files asks before it writes.
//! A kind that recovery could not finish is [`block`]ed until the next start.
//!
//! No kind of today has both tables and files, so the writers of today need no check: the tables
//! serialise on SQLite's lock and a folder that is written during its removal is only made again.
//! The first kind of both is the self-test (spec 111), which asks [`writers_allowed`].

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use super::KindId;
use crate::error::HaexError;

static CLEARING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static BLOCKED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn with<R>(set: &Mutex<Option<HashSet<String>>>, f: impl FnOnce(&mut HashSet<String>) -> R) -> R {
    let mut guard = set.lock().unwrap_or_else(PoisonError::into_inner);
    f(guard.get_or_insert_with(HashSet::new))
}

/// Holds the barrier of one kind until it is dropped.
#[derive(Debug)]
pub struct Clearing {
    kind: String,
}

impl Drop for Clearing {
    fn drop(&mut self) {
        with(&CLEARING, |set| set.remove(&self.kind));
    }
}

/// Marks `kind` as being deleted. A kind that is already being deleted, or that recovery blocked, is
/// busy: the command never waits.
pub fn begin(kind: &KindId) -> Result<Clearing, HaexError> {
    let id = kind.to_string();
    if with(&BLOCKED, |set| set.contains(&id)) {
        return Err(HaexError::LocalDataBusy {
            kind_id: id,
            reason: "an earlier deletion did not finish; restart the app".to_owned(),
        });
    }
    if !with(&CLEARING, |set| set.insert(id.clone())) {
        return Err(HaexError::LocalDataBusy {
            kind_id: id,
            reason: "it is being deleted".to_owned(),
        });
    }
    Ok(Clearing { kind: id })
}

/// Whether a writer of `kind` may write now.
pub fn writers_allowed(kind: &KindId) -> bool {
    let id = kind.as_str();
    !with(&CLEARING, |set| set.contains(id)) && !with(&BLOCKED, |set| set.contains(id))
}

/// Keeps the writers of `kind` out until the next start.
pub fn block(kind: &KindId) {
    with(&BLOCKED, |set| set.insert(kind.to_string()));
}

/// Lifts a block; only a test needs it, the app restarts.
#[cfg(test)]
pub fn unblock(kind: &KindId) {
    with(&BLOCKED, |set| set.remove(kind.as_str()));
}
