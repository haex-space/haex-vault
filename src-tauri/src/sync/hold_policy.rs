//! The holds haex-vault adds to haex-crdt's (spec 118, FR-007, FR-008, research R8; spec 017,
//! research R10, R11).
//!
//! haex-crdt holds a change group that cannot apply yet: a table or column it writes is
//! missing, its row is incomplete, an earlier group of its scope waits. It asks
//! [`ExtensionHolds`] first, for two things only haex-vault knows:
//!
//! - **The scope.** Every extension is a hold scope of its own, named by its table prefix, so
//!   the groups of one extension wait behind its earlier held groups without stopping another
//!   extension or the core tables, and each extension has a limit of its own.
//! - **Reasons of its own.** A group of an extension waits while the clearing up for its data
//!   deletion is due (`awaiting_purge`: the clear-up would drop it, it belongs to a reinstall),
//!   and while a development version owns the prefix here (`dev_version`). A group that writes a
//!   table or column an extension lacks, although this device is up to date with it, is one a
//!   device with an older version wrote: it can never apply as it is, and is held for a fresh
//!   copy ([`Hold::Refetch`]; today's `outdated_origin`).
//!
//! Everything else is the crate's: a missing table or column of an extension that is not up to
//! date here, the queue behind an earlier group, a row that cannot be created yet. The policy
//! reads the registry on the transaction the group is classified in, so what an earlier group of
//! the same call wrote, a removal or the migrations of a newer version, is seen by the next
//! ([`crate::sync::inbound`] ends a call after such a group).
//!
//! Changes older than an extension's data deletion never reach the crate: the receiver drops
//! them first, and the clear-up discards what is held up to the deletion
//! ([`crate::extensions::registry::purge`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use haex_crdt::rusqlite::Connection;
use haex_crdt::{ColumnChange, GroupView, Hold, HoldPolicy};

use crate::extensions::ids::ExtensionTable;
use crate::storage::query::Raw;
use crate::sync::column_signer::DeviceSigner;

mod state;
pub(crate) use state::{prefix_of, Removals};

/// Why a group waits until the clear-up for its extension's data deletion has run.
pub const AWAITING_PURGE: &str = "awaiting_purge";
/// Why a group waits until the development version of its extension is unloaded.
pub const DEV_VERSION: &str = "dev_version";

/// haex-crdt's delete log, a synced table like any other.
pub(crate) const DELETED_ROWS_TABLE: &str = "haex_deleted_rows";

/// The [`HoldPolicy`] of every vault: one scope per extension, three reasons of its own.
pub struct ExtensionHolds {
    /// Tells which device this is; the state of an extension is per device.
    signer: DeviceSigner,
}

impl ExtensionHolds {
    /// The policy of the store whose bootstrap registered `signer`.
    pub fn new(signer: DeviceSigner) -> Self {
        Self { signer }
    }
}

/// The extension table `name` names; `None` for every other table. Quick for the common case, a
/// core table: extension tables carry the `__` separator.
pub(crate) fn extension_table(name: &str) -> Option<ExtensionTable> {
    if !name.contains("__") {
        return None;
    }
    ExtensionTable::parse(name).ok()
}

/// The tables the delete markers of a group delete from, by marker row.
pub(crate) fn marker_targets(columns: &[ColumnChange]) -> HashMap<String, String> {
    columns
        .iter()
        .filter(|c| c.table_name == DELETED_ROWS_TABLE && c.column_name == "table_name")
        .filter_map(|c| Some((c.row_pks.clone(), c.value.as_str()?.to_owned())))
        .collect()
}

/// The table a change writes to as far as its extension is concerned: for a delete marker the
/// table whose row it deletes.
pub(crate) fn effective<'a>(
    change: &'a ColumnChange,
    targets: &'a HashMap<String, String>,
) -> Option<&'a str> {
    if change.table_name == DELETED_ROWS_TABLE {
        targets.get(&change.row_pks).map(String::as_str)
    } else {
        Some(&change.table_name)
    }
}

/// What a group writes to the tables of one extension: per table, the columns it names (none for
/// a delete marker, which only needs the table).
type Touched<'a> = BTreeMap<String, BTreeSet<&'a str>>;

/// The extensions a group touches, in the order they first appear, with the tables and columns.
fn touched(changes: &[ColumnChange]) -> Vec<(String, Touched<'_>)> {
    let targets = marker_targets(changes);
    let mut found: Vec<(String, Touched<'_>)> = Vec::new();
    for change in changes {
        let Some(name) = effective(change, &targets) else {
            continue;
        };
        let Some(table) = extension_table(name) else {
            continue;
        };
        let prefix = table.prefix.to_string();
        let index = found
            .iter()
            .position(|(known, _)| *known == prefix)
            .unwrap_or_else(|| {
                found.push((prefix, Touched::new()));
                found.len() - 1
            });
        let columns = found[index].1.entry(name.to_ascii_lowercase()).or_default();
        if change.table_name != DELETED_ROWS_TABLE {
            columns.insert(&change.column_name);
        }
    }
    found
}

impl HoldPolicy for ExtensionHolds {
    fn scope(&self, table_name: &str) -> Option<String> {
        extension_table(table_name).map(|table| table.prefix.to_string())
    }

    fn hold(&self, conn: &Connection, group: &GroupView<'_>) -> haex_crdt::Result<Option<Hold>> {
        let touched = touched(group.changes);
        if touched.is_empty() {
            return Ok(None);
        }
        let mut q = Raw(conn);
        let removals = Removals::read(&mut q)?;
        let dev = crate::extensions::dev::prefixes(&mut q)?;
        let mut settled = None;
        for (prefix, tables) in &touched {
            // Newer than a removal this device has not cleared up for: the clear-up would drop it.
            if removals.pending.contains(prefix) {
                return Ok(Some(Hold::Reason(AWAITING_PURGE.to_owned())));
            }
            // A development version owns that prefix here until it is unloaded.
            if dev.contains(prefix) {
                return Ok(Some(Hold::Reason(DEV_VERSION.to_owned())));
            }
            // Dropped or renamed by a migration this device applied: the origin is behind.
            if lacks(&mut q, tables)? {
                let device = self.signer.device_uuid();
                let settled = match &settled {
                    Some(settled) => settled,
                    None => settled.insert(match device {
                        Some(device) => state::settled(&mut q, device)?,
                        None => Default::default(),
                    }),
                };
                if settled.contains(prefix) {
                    return Ok(Some(Hold::Refetch));
                }
            }
        }
        Ok(None)
    }
}

/// Whether a table of `tables` is missing here, or a column a group writes to it.
fn lacks(q: &mut Raw<'_>, tables: &Touched<'_>) -> haex_crdt::Result<bool> {
    for (table, written) in tables {
        let Some(columns) = state::columns(q, table)? else {
            return Ok(true);
        };
        if written.iter().any(|column| {
            !column.ends_with("_no_sync") && !columns.contains(&column.to_ascii_lowercase())
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
#[path = "hold_policy_tests.rs"]
mod tests;
