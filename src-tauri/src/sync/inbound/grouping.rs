//! Splitting a page of changes into transaction groups and describing the tables they touch.

use super::{InboundError, DELETED_ROWS_TABLE};
use crate::sync::change::Change;
use haex_crdt::{compare_hlc_strings, ColumnChange};
use std::cmp::Ordering;

/// Logs and counts received cells haex-crdt skipped for a table or column this device lacks.
/// Parking catches those before; any left means a check missed one, or a clear-up dropped the
/// table meanwhile.
pub(super) fn report_unknown_columns(outcome: &haex_crdt::ApplyOutcome) -> usize {
    let (columns, tables) = (
        outcome.report.skipped_unknown_column,
        outcome.report.skipped_unknown_table,
    );
    if columns > 0 {
        log::error!("sync: {columns} received cells named a column this device lacks");
    }
    if tables > 0 {
        log::error!("sync: {tables} received cells named a table this device lacks");
    }
    columns + tables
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

pub(super) type SizedChange = (Change, u64);

pub(super) type SizedGroup = (String, Vec<SizedChange>);

/// Splits `changes` into groups of one transaction HLC, which must follow
/// in ascending order.
pub(super) fn groups(changes: Vec<SizedChange>) -> Result<Vec<SizedGroup>, InboundError> {
    let mut groups: Vec<SizedGroup> = Vec::new();
    for (change, bytes) in changes {
        match groups.last_mut() {
            Some((hlc, group)) if *hlc == change.hlc => group.push((change, bytes)),
            Some((hlc, _)) if compare_hlc_strings(&change.hlc, hlc) != Ordering::Greater => {
                return Err(InboundError::Malformed("groups out of HLC order"));
            }
            _ => groups.push((change.hlc.clone(), vec![(change, bytes)])),
        }
    }
    Ok(groups)
}
