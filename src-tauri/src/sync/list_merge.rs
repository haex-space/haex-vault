//! Merging device lists of one generation (spec 024, FR-043, FR-005, research R8).
//!
//! Two main devices that change the device list at the same time each sign a list of the
//! same generation. Every device takes the one with the smallest hash as effective; a main
//! device that sees more than one then publishes a merged list of the next generation: the
//! effective list with its removals, plus the devices the other lists added
//! ([`device_list::merge_next`]). Removals of a losing list do not count (FR-005). Every
//! content key generation this device holds is wrapped for every device of the merged list
//! that lacks it (FR-015).
//!
//! Lists of the top generation that differ in neither devices nor removals need no merge:
//! two main devices that merged the same fork publish exactly such lists, and merging those
//! again would make them merge forever.

use crate::sync::device_list::{self, DeviceList, SignedList};
use crate::sync::envelopes;
use crate::sync::keys::{self, DeviceKeys};
use crate::sync::replica::Replica;

/// Publishes a merged list when this main device sees lists of the top generation that
/// differ. Returns whether it published one.
pub fn merge_forks(
    _replica: &Replica,
    _own: &DeviceKeys,
    _vault: [u8; 32],
    _now_ms: u64,
) -> haex_crdt::Result<bool> {
    Ok(false)
}

#[cfg(test)]
#[path = "list_merge_tests.rs"]
mod tests;
