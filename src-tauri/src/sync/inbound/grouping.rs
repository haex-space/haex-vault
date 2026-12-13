//! Splitting a page of changes into transaction groups and describing the tables they touch.

use super::InboundError;
use crate::sync::change::Change;
use crate::sync::hold_policy::{effective, extension_table, marker_targets, DELETED_ROWS_TABLE};
use haex_crdt::{compare_hlc_strings, ColumnChange};
use std::cmp::Ordering;
use std::collections::HashSet;

/// Refuses a group that writes a table this device does not sync, and a device-local table of
/// an extension (spec 017, research R10): the first is a schema mismatch the handshake should
/// have caught, or a device-local table another device must never send; the second is a protocol
/// error. An extension's table this device has not created yet is no such case: haex-crdt holds
/// the group ([`crate::sync::hold_policy`]).
pub(super) fn check_tables(
    synced: &HashSet<String>,
    columns: &[ColumnChange],
) -> Result<(), InboundError> {
    let targets = marker_targets(columns);
    for change in columns {
        if !synced.contains(&change.table_name) && extension_table(&change.table_name).is_none() {
            return Err(InboundError::UnknownTable(change.table_name.clone()));
        }
        if let Some(target) = effective(change, &targets) {
            if extension_table(target).is_some_and(|table| table.table.ends_with("_no_sync")) {
                return Err(InboundError::DeviceLocalTable(target.to_owned()));
            }
        }
    }
    Ok(())
}

/// The table a change touches as the views see it: for a delete marker the
/// table whose row it deletes.
pub(super) fn changed_table(change: &ColumnChange) -> Option<String> {
    if change.table_name != DELETED_ROWS_TABLE {
        return Some(change.table_name.clone());
    }
    (change.column_name == "table_name")
        .then(|| change.value.as_str().map(str::to_string))
        .flatten()
}

/// The table a held group's table name stands for: none for the delete log, whose changes name
/// the table they delete from only in their cells.
pub(super) fn changed_table_name(table: &str) -> Option<String> {
    (table != DELETED_ROWS_TABLE).then(|| table.to_owned())
}

pub(super) type SizedChange = (Change, u64);

pub(super) type SizedGroup = (String, Vec<SizedChange>);

/// Splits `changes` into groups of one delivery HLC (a transaction's HLC, or the stamp a change
/// is shipped again under), which must follow in ascending order.
pub(super) fn groups(changes: Vec<SizedChange>) -> Result<Vec<SizedGroup>, InboundError> {
    let mut groups: Vec<SizedGroup> = Vec::new();
    for (change, bytes) in changes {
        match groups.last_mut() {
            Some((hlc, group)) if hlc == change.delivery_hlc() => group.push((change, bytes)),
            Some((hlc, _))
                if compare_hlc_strings(change.delivery_hlc(), hlc) != Ordering::Greater =>
            {
                return Err(InboundError::Malformed("groups out of HLC order"));
            }
            _ => groups.push((change.delivery_hlc().to_string(), vec![(change, bytes)])),
        }
    }
    Ok(groups)
}
