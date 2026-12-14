//! Changes older than the data deletion of their extension (spec 017, research R11). Part of
//! [`super`].
//!
//! An extension removed with "delete data" has a `purge_hlc`. Every change to its tables older
//! than that is dropped before it reaches haex-crdt; newer ones belong to a reinstall and wait
//! until this device has cleared up for the removal ([`crate::sync::hold_policy`]).

use std::cmp::Ordering;
use std::collections::HashMap;

use haex_crdt::{compare_hlc_strings, ColumnChange};

use super::Group;
use crate::storage::query;
use crate::sync::hold_policy::{
    effective, extension_table, marker_targets, Removals, DELETED_ROWS_TABLE,
};

/// The highest "delete data" `purge_hlc` per extension prefix, when any group of `groups` writes
/// an extension table: read now, so a removal an earlier step applied counts.
pub(super) fn purges_for(
    db: &haex_crdt::Database,
    groups: &[Group],
) -> haex_crdt::Result<HashMap<String, String>> {
    let touches_extension = groups.iter().flat_map(|group| &group.columns).any(|c| {
        extension_table(&c.table_name).is_some()
            || (c.table_name == DELETED_ROWS_TABLE
                && c.column_name == "table_name"
                && c.value.as_str().and_then(extension_table).is_some())
    });
    if !touches_extension {
        return Ok(HashMap::new());
    }
    Ok(query::read(db, |r| Removals::read(r))?.purges)
}

/// `columns` of the group at `hlc` without the changes older than their extension's data
/// deletion.
pub(super) fn without_purged(
    purges: &HashMap<String, String>,
    hlc: &str,
    columns: Vec<ColumnChange>,
) -> Vec<ColumnChange> {
    if purges.is_empty() {
        return columns;
    }
    let targets = marker_targets(&columns);
    let purged = |change: &ColumnChange| {
        effective(change, &targets)
            .and_then(extension_table)
            .and_then(|table| purges.get(&table.prefix.to_string()))
            .is_some_and(|purge| compare_hlc_strings(hlc, purge) == Ordering::Less)
    };
    columns.into_iter().filter(|c| !purged(c)).collect()
}
