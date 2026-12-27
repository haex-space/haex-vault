//! Receiving a pull (spec 024, FR-013, FR-014, FR-019, research R4, R5; spec 118, FR-006).
//!
//! Pages are grouped by transaction HLC; a group has exactly one origin. A
//! group still continuing on the next page stays buffered and is applied
//! once complete. Per complete group:
//!
//! - a table this device does not sync aborts the pull without progress (a
//!   schema mismatch the handshake should have caught, or a device-local
//!   table another device must never send), unless it is an extension's
//!   table this device has not created yet: then haex-crdt holds the group
//!   ([`crate::sync::hold_policy`], spec 017 research R10);
//! - a group larger than `max_transaction_bytes` by haex-crdt's own rule
//!   aborts the pull;
//! - a group whose origin a known valid device list names as removed, with
//!   an HLC beyond its limit, is rejected (R5);
//! - a delete of a device list or key row is dropped;
//! - a change older than the data deletion of its extension is dropped
//!   ([`purged`], R11);
//! - the rest goes to `Database::apply_remote_changes`, a few hundred groups per transaction,
//!   so a close waits for one such step at most and then stops the pull.
//!
//! haex-crdt holds what cannot apply yet, retries it, and keeps the progress per origin below a
//! group it refused (spec 118, FR-006). After the last page the progress rises to what the sender
//! served ([`haex_crdt::Database::finish_pull`]). An origin on no list is accepted: an own device
//! vouches for what it delivers (FR-021).

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashSet};

use haex_crdt::{compare_hlc_strings, ColumnChange, RefusalReason};
use uuid::Uuid;

use crate::storage::query;
use crate::sync::change::{group_bytes, join_parts_with_sizes, Change, ChangeError, Page};
use crate::sync::progress::{self, Vector};
use crate::sync::replica::{synced_tables, Replica};
use crate::sync::resync::RowKey;

#[path = "inbound_removal.rs"]
mod removal;
use removal::{is_removed_at, removal_limits};

mod grouping;
mod limit;
mod purged;
pub(crate) mod retry;
mod steps;

use grouping::{check_tables, groups, without_protected_deletes};
use steps::{steps, Group};

// ponytail: 256 groups per transaction. Ceiling: a close waits for one such step, which grows with
// the size of the rows. Upgrade path: count bytes instead of groups.
/// How many groups one transaction applies at most; a close may stop the pull between two
/// transactions ([`steps::steps`]).
const APPLY_CHUNK: usize = 256;

#[cfg(test)]
thread_local! {
    /// Runs after every applied step on this thread, so a test can close the vault between two.
    pub(crate) static AFTER_STEP: std::cell::RefCell<Option<Box<dyn FnMut()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Slack on top of `max_transaction_bytes` for a buffered group's encoded
/// size, which exceeds its SQL size by quoting and hex.
const BUFFER_SLACK: usize = 1024 * 1024;

/// Why a pull stops; nothing of the failing page is applied.
#[derive(Debug, thiserror::Error)]
pub enum InboundError {
    #[error("the pull names table {0}, which this device does not sync")]
    UnknownTable(String),
    #[error("the pull carries {0}, a device-local table of an extension")]
    DeviceLocalTable(String),
    #[error("a transaction group of {bytes} bytes exceeds the limit of {limit} bytes")]
    GroupTooLarge { bytes: usize, limit: usize },
    #[error("malformed page: {0}")]
    Malformed(&'static str),
    #[error(transparent)]
    Change(#[from] ChangeError),
    #[error(transparent)]
    Crdt(#[from] haex_crdt::Error),
    /// The vault started to close; what was applied stays, progress does not rise past it, and
    /// the next pull fetches the rest.
    #[error(transparent)]
    Closing(#[from] crate::sync::replica::Closing),
}

/// What one page did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Received {
    /// Tables with at least one applied change, for the follow-up work after a pull.
    pub tables: BTreeSet<String>,
    /// Groups rejected under research R5.
    pub rejected_groups: usize,
    /// Groups haex-crdt holds for now: a table or column of an extension this device lacks, a
    /// row that waits for its other cells, an extension that waits for a clear-up (spec 118).
    pub held_groups: usize,
    /// Groups held earlier that this page let apply.
    pub released_groups: usize,
    /// Wire bytes of the groups this page stored, applied or held; a group still continuing on
    /// the next page counts once it is complete, a refused or rejected group never. A group kept
    /// without its cells of an unknown signer counts whole.
    pub stored_bytes: u64,
    /// This was the last page of the pull.
    pub done: bool,
}

/// The receiving side of one pull.
#[derive(Debug, Default)]
pub struct Inbox {
    /// The start of a group that continues on the next page.
    pending: Vec<Change>,
    /// The last complete group received for each origin in this pull.
    /// Retaining this across pages prevents a malformed pull from advancing
    /// an origin past a later group and then applying an older group that can
    /// never be requested again.
    last_received: Vector,
    finished: bool,
    /// Set for the pull of a resync snapshot: what it carried.
    snapshot: Option<Snapshot>,
    /// The extensions whose held groups reached the limit in this pull; the state of each is
    /// marked on every page, since its registry row can arrive after the refused group.
    limited: BTreeSet<String>,
    /// The device that sends the pull, as the security log names it ([`Inbox::from_device`]).
    sender: Option<String>,
}

/// What a snapshot pull carried, for pruning what it did not
/// ([`crate::sync::resync`]).
#[derive(Debug, Default)]
struct Snapshot {
    rows: HashSet<RowKey>,
    served: Vector,
    /// Origins with a group haex-crdt refused for its scope's limit, or with cells of an unknown
    /// signer left out: their progress stays below it, so the snapshot does not cover them.
    refused: HashSet<Uuid>,
}

impl Inbox {
    /// Creates an empty receiver for an ordinary pull.
    pub fn new() -> Self {
        Self::default()
    }

    /// An inbox for the pull of a resync snapshot, which remembers the rows
    /// it applied.
    pub fn for_snapshot() -> Self {
        Self {
            snapshot: Some(Snapshot::default()),
            ..Self::default()
        }
    }

    /// Names the device that sends this pull, so a group refused for its signature is logged
    /// with it (spec 118, FR-017).
    pub fn from_device(mut self, sender: String) -> Self {
        self.sender = Some(sender);
        self
    }

    /// The sending device as the security log names it.
    fn sender(&self) -> &str {
        self.sender.as_deref().unwrap_or("not named")
    }

    /// The rows a finished snapshot carried and the progress its sender
    /// served against; `None` for an ordinary pull or an unfinished one.
    pub fn into_snapshot(self) -> Option<(HashSet<RowKey>, Vector)> {
        self.snapshot
            .filter(|_| self.finished)
            .map(|s| (s.rows, s.served))
    }

    /// Checks and applies the complete groups of `page`.
    pub fn receive(&mut self, replica: &Replica, page: Page) -> Result<Received, InboundError> {
        if self.finished {
            return Err(InboundError::Malformed("a page after the last one"));
        }
        if page.group_continues && (!page.more || page.changes.is_empty()) {
            return Err(InboundError::Malformed(
                "a continuing group on the last page or on an empty page",
            ));
        }
        let _held = replica.hold()?;
        let db = replica.db();
        let limit = db.max_transaction_bytes();
        // Device removal publishes its limit under the same exchange lock. Read the
        // current limits only after acquiring that lock and keep it until the changes
        // and their progress are committed, so a removal cannot race this admission
        // decision (FR-027, research R5).
        let _exchange = replica.exchange();

        let mut changes = std::mem::take(&mut self.pending);
        changes.extend(page.changes);
        if page.group_continues {
            let open_hlc = changes.last().map(|c| c.delivery_hlc().to_string());
            let split = changes
                .iter()
                .rposition(|c| Some(c.delivery_hlc()) != open_hlc.as_deref())
                .map_or(0, |i| i + 1);
            self.pending = changes.split_off(split);
            let buffered: usize = self.pending.iter().map(Change::wire_size).sum();
            if buffered > limit.saturating_mul(2).saturating_add(BUFFER_SLACK) {
                return Err(InboundError::GroupTooLarge {
                    bytes: buffered,
                    limit,
                });
            }
        }

        let groups = groups(join_parts_with_sizes(changes)?)?;
        let (synced, limits) = query::read(db, |r| {
            Ok((
                synced_tables(r)?.into_iter().collect::<HashSet<_>>(),
                removal_limits(r)?,
            ))
        })?;

        let mut received = Received {
            done: !page.more,
            ..Received::default()
        };
        let mut arrived: Vec<Group> = Vec::new();
        let mut group_updates = Vector::new();
        for (hlc, group) in groups {
            let origin = progress::origin_of(&hlc)
                .ok_or(InboundError::Malformed("an HLC without origin"))?;
            if self
                .last_received
                .get(&origin)
                .is_some_and(|last| compare_hlc_strings(&hlc, last) != Ordering::Greater)
            {
                return Err(InboundError::Malformed(
                    "groups out of HLC order across pages",
                ));
            }
            let columns = group
                .iter()
                .map(|(change, _)| change.to_column())
                .collect::<Result<Vec<_>, _>>()?;
            let wire_bytes = group
                .iter()
                .map(|(_, bytes)| *bytes)
                .fold(0, u64::saturating_add);
            let bytes = group_bytes(&columns)?;
            if bytes > limit {
                return Err(InboundError::GroupTooLarge { bytes, limit });
            }
            check_tables(&synced, &columns)?;
            progress::raise(&mut group_updates, origin, hlc.clone());
            if is_removed_at(&limits, origin, &hlc) {
                received.rejected_groups += 1;
                continue;
            }
            arrived.push(Group {
                origin,
                hlc,
                columns: without_protected_deletes(columns),
                wire_bytes,
            });
        }

        for range in steps(&arrived, APPLY_CHUNK) {
            if replica.closing() {
                return Err(crate::sync::replica::Closing.into());
            }
            self.apply_step(db, &mut arrived[range], &mut received)?;
            #[cfg(test)]
            AFTER_STEP.with_borrow_mut(|hook| {
                if let Some(hook) = hook {
                    hook();
                }
            });
        }
        if !self.limited.is_empty() {
            let now_ms = crate::passwords::clock::unix_millis(std::time::SystemTime::now());
            limit::note_limited(db, &self.limited, now_ms)?;
        }
        if !page.more {
            // The last step may have ended without another loop turn to notice a close.
            if replica.closing() {
                return Err(crate::sync::replica::Closing.into());
            }
            self.finish(db, page.served, &mut received)?;
        }
        for (origin, hlc) in group_updates {
            progress::raise(&mut self.last_received, origin, hlc);
        }
        Ok(received)
    }

    /// Applies one step of groups in a transaction of haex-crdt's: what cannot apply yet is held
    /// there, a group whose scope is full is refused, and the progress of every other origin
    /// moves with the groups kept.
    fn apply_step(
        &mut self,
        db: &haex_crdt::Database,
        groups: &mut [Group],
        received: &mut Received,
    ) -> Result<(), InboundError> {
        // Read now, so a removal an earlier step applied counts (R11).
        let purges = purged::purges_for(db, groups)?;
        let mut sent: Vec<(Uuid, String, u64, BTreeSet<String>)> = Vec::with_capacity(groups.len());
        let mut accepted: Vec<ColumnChange> = Vec::new();
        for group in groups.iter_mut() {
            let columns =
                purged::without_purged(&purges, &group.hlc, std::mem::take(&mut group.columns));
            if let Some(snapshot) = &mut self.snapshot {
                snapshot.rows.extend(
                    columns
                        .iter()
                        .map(|c| (c.table_name.clone(), c.row_pks.clone())),
                );
            }
            let tables = columns.iter().filter_map(grouping::changed_table).collect();
            accepted.extend(columns);
            sent.push((group.origin, group.hlc.clone(), group.wire_bytes, tables));
        }
        if accepted.is_empty() {
            received.stored_bytes = sent
                .iter()
                .fold(received.stored_bytes, |sum, (.., wire, _)| {
                    sum.saturating_add(*wire)
                });
            return Ok(());
        }
        let outcome = db.apply_remote_changes(accepted)?;
        let groups_of = &outcome.groups;
        crate::sync::security_log::refused_groups(&groups_of.refused, self.sender());
        for (origin, hlc, wire, tables) in sent {
            let mut refused_whole = false;
            for refused in groups_of
                .refused
                .iter()
                .filter(|r| r.origin == origin && r.hlc == hlc)
            {
                self.note_refusal(refused);
                // Only the cells of an unknown signer were left out; the rest is held or applied.
                refused_whole |= refused.reason != RefusalReason::UnknownSigner;
            }
            if refused_whole {
                continue;
            }
            received.stored_bytes = received.stored_bytes.saturating_add(wire);
            if groups_of
                .held
                .iter()
                .any(|h| h.origin == origin && h.hlc == hlc)
            {
                received.held_groups += 1;
            } else {
                received.tables.extend(tables);
            }
        }
        received.released_groups += groups_of.released.len();
        if !outcome.skipped.is_empty() {
            log::debug!(
                "sync: {} received cells kept the local value",
                outcome.skipped.len()
            );
        }
        Ok(())
    }

    /// Notes a group haex-crdt refused. At the limit of its extension the origin's progress stays
    /// below it, so the next pull sends it again, and the extension shows the limit
    /// (FR-009). It also stays below the cells of an unknown signer that were left out beside a
    /// held group. A group without a valid signature is a security event (spec 118, FR-017),
    /// logged by [`crate::sync::security_log`]; haex-crdt lets the progress pass it.
    fn note_refusal(&mut self, refused: &haex_crdt::Refused) {
        if let Some(snapshot) = &mut self.snapshot {
            if matches!(
                refused.reason,
                RefusalReason::Limit | RefusalReason::UnknownSigner
            ) {
                snapshot.refused.insert(refused.origin);
            }
        }
        if refused.reason != RefusalReason::Limit {
            return;
        }
        match &refused.scope {
            Some(prefix) => {
                if self.limited.insert(prefix.clone()) {
                    log::warn!(
                        "sync: held groups of extension {prefix} reached their limit; \
                         its origin's progress waits until it is installed or removed"
                    );
                }
            }
            None => log::warn!(
                "sync: held groups without an extension reached their limit; \
                 the progress of {} waits",
                refused.origin
            ),
        }
    }

    /// Ends the pull on its last page: the progress rises to what the sender served, below every
    /// group refused, and what is held is retried ([`retry`]). A snapshot keeps the progress for
    /// the prune, which ends it ([`crate::sync::resync`]).
    fn finish(
        &mut self,
        db: &haex_crdt::Database,
        served: Vector,
        received: &mut Received,
    ) -> Result<(), InboundError> {
        self.finished = true;
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.served = served
                .into_iter()
                .filter(|(origin, _)| !snapshot.refused.contains(origin))
                .collect();
        } else {
            db.finish_pull(&served)?;
            let released = retry::retry_after_pull(db);
            received.released_groups += released.groups;
            received.tables.extend(released.tables);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "inbound_tests.rs"]
pub(crate) mod tests;
