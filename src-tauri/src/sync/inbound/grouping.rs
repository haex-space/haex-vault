//! Splitting a page of changes into transaction groups and describing the tables they touch.

use super::{InboundError, DELETED_ROWS_TABLE};
use crate::sync::change::Change;
use haex_crdt::{compare_hlc_strings, ColumnChange, HeldReason};
use std::cmp::Ordering;

/// Logs and counts received cells haex-crdt held for a table or column this device lacks.
/// Parking catches those before; any left means a check missed one, or a clear-up dropped the
/// table meanwhile. The crate keeps them and applies them once the table or column exists.
pub(super) fn report_unknown_columns(outcome: &haex_crdt::ApplyOutcome) -> usize {
    let held = outcome
        .groups
        .held
        .iter()
        .filter(|group| {
            matches!(
                group.reason,
                HeldReason::MissingTable(_) | HeldReason::MissingColumn { .. }
            )
        })
        .count();
    if held > 0 {
        log::error!("sync: {held} received groups name a table or column this device lacks");
    }
    held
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
