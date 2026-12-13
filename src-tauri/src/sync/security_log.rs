//! Security events of the sync (spec 118, FR-017, research R11).
//!
//! haex-crdt refuses a change group with a change whose signature does not verify against a device
//! of the vault, and applies the batch's other groups. Each such refusal goes to the diagnostic log
//! as a warning under a target of its own, so the message-history page (spec 117) can filter for
//! these events. A group held earlier and refused on a retry names no sender: the vault does not
//! keep which device delivered it.

use haex_crdt::{RefusalReason, Refused};

/// The log target of security events.
pub const TARGET: &str = "haex-security";

/// Who delivered a group refused on a retry of the groups haex-crdt held.
pub const EARLIER_DELIVERY: &str = "of an earlier delivery";

/// Logs every group of `refused` that has no valid signature, naming the device `sender` that
/// delivered it.
pub fn refused_groups<'a>(refused: impl IntoIterator<Item = &'a Refused>, sender: &str) {
    for group in refused {
        if matches!(group.reason, RefusalReason::Signature { .. }) {
            log::warn!(
                target: TARGET,
                "sync: refused change group {} {} from device {sender}",
                group.origin,
                group.hlc
            );
        }
    }
}

#[cfg(test)]
#[path = "security_log_tests.rs"]
mod tests;
