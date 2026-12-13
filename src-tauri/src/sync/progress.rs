//! Progress per origin device, as the sync compares it (spec 024, FR-019, research R4).
//!
//! Every cell carries the node id of the device that wrote it in its HLC; that node id is the
//! writer's `vault_device_uuid`, the origin. A device's progress for an origin is the highest HLC
//! up to which it has received every change of that origin. haex-crdt stores it, raises it only in
//! the transaction that keeps what it covers, and holds it back below a refused group (spec 118,
//! FR-006, FR-012); this module only compares vectors. For itself a device is complete up to the
//! newest cell it wrote ([`crate::sync::replica::Replica::progress`]).

use std::cmp::Ordering;

use haex_crdt::{compare_hlc_strings, hlc_origin};
use uuid::Uuid;

/// Progress per origin: origin → highest HLC covered. A missing origin means "nothing".
pub type Vector = haex_crdt::ProgressVector;

/// The origin of an HLC: the `vault_device_uuid` haex-crdt built its node id from.
pub fn origin_of(hlc: &str) -> Option<Uuid> {
    hlc_origin(hlc)
}

/// Whether `hlc` lies beyond `cursor`; everything lies beyond "nothing".
pub fn is_beyond(hlc: &str, cursor: Option<&String>) -> bool {
    cursor.is_none_or(|cursor| compare_hlc_strings(hlc, cursor) == Ordering::Greater)
}

/// Whether `theirs` covers any origin further than `ours`: then there is something to pull from
/// them.
pub fn has_more(theirs: &Vector, ours: &Vector) -> bool {
    theirs
        .iter()
        .any(|(origin, hlc)| is_beyond(hlc, ours.get(origin)))
}

/// Raises `vector[origin]` to `hlc` if that is further.
pub fn raise(vector: &mut Vector, origin: Uuid, hlc: String) {
    if is_beyond(&hlc, vector.get(&origin)) {
        vector.insert(origin, hlc);
    }
}

/// Raises `current` to `hlc` if that is further.
pub fn raise_option(current: &mut Option<String>, hlc: String) {
    if is_beyond(&hlc, current.as_ref()) {
        *current = Some(hlc);
    }
}

#[cfg(test)]
#[path = "progress_tests.rs"]
mod tests;
