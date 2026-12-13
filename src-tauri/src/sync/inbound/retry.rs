//! The retry after a pull (spec 017, research R10; spec 118, FR-006). Part of [`super`].
//!
//! haex-crdt retries held groups itself after a migration and whenever a batch can complete
//! them. A pull can change what holds a group without any of that: it can drop a group marked
//! for a fresh copy that its origin passed without bringing one, and the groups of its extension
//! that waited behind it are then free; an extension can have become ready while the pull ran.
//! Retrying once at the end of every pull that leaves something held covers both. Nothing held,
//! nothing to do.

use std::collections::{BTreeSet, HashMap};

use haex_crdt::{Database, HeldGroup};
use uuid::Uuid;

use super::grouping::changed_table_name;
use crate::sync::security_log;

/// What [`retry_after_pull`] released.
#[derive(Debug, Default)]
pub(crate) struct Released {
    /// Groups held before that apply now.
    pub groups: usize,
    /// The tables they changed, for the follow-up work after a pull.
    pub tables: BTreeSet<String>,
}

/// Retries every held group when any is held; a failure is logged and leaves them held.
pub(crate) fn retry_after_pull(db: &Database) -> Released {
    try_retry(db).unwrap_or_else(|error| {
        log::warn!("sync: retrying the held groups failed: {error}");
        Released::default()
    })
}

/// Retries every held group when any is held, and tells what it released. A group that fails
/// its signature on this retry is refused and logged as a security event.
pub(crate) fn try_retry(db: &Database) -> haex_crdt::Result<Released> {
    let held = db.held_groups()?;
    if held.is_empty() {
        return Ok(Released::default());
    }
    let outcome = db.retry_held()?;
    security_log::refused_groups(&outcome.refused, security_log::EARLIER_DELIVERY);
    // Looked up once: a large backlog released at once would otherwise be scanned per group.
    let held: HashMap<(Uuid, &str), &HeldGroup> = held
        .iter()
        .map(|h| ((h.origin, h.hlc.as_str()), h))
        .collect();
    let tables = outcome
        .released
        .iter()
        .flat_map(|group| {
            held.get(&(group.origin, group.hlc.as_str()))
                .into_iter()
                .flat_map(|h| &h.tables)
        })
        .filter_map(|table| changed_table_name(table))
        .collect();
    Ok(Released {
        groups: outcome.released.len(),
        tables,
    })
}
