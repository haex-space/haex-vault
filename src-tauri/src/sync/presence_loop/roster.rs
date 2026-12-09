//! This device's presence-relevant state read from storage: its standing on the list and the keys it holds.

use super::OTHER_MAILBOXES;
use crate::sync::admission::{self};
use crate::sync::presence::PresenceError;
use std::collections::HashSet;

/// Where this device stands on the effective list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// The list names it.
    Listed,
    /// Neither named nor removed: a copy of a linked device's vault file, or
    /// a device in the middle of a link.
    Unlisted,
    /// The list removed it (FR-027).
    Removed,
}

/// This device's current presence-relevant state: the content key it holds
/// (R9: skipping a generation wrapped for a removed device), the effective
/// list's generation, and the device keys that list currently names.
pub(crate) struct Roster {
    pub(super) content_key: [u8; 32],
    /// Other keys this device holds (content_keys::listening_keys); presence only listens with them.
    pub(super) other_keys: Vec<[u8; 32]>,
    pub(super) list_generation: u64,
    /// Each device the list names, with the endpoint it names for it.
    pub(super) effective_devices: Vec<([u8; 32], [u8; 32])>,
    /// Keys that share a device id with another key.
    pub(super) conflicting: HashSet<[u8; 32]>,
    /// Devices the effective list names or removed.
    pub(super) settled: HashSet<[u8; 32]>,
    pub(super) standing: Standing,
    /// This device has a link record: it is being linked right now.
    pub(super) pending_link: bool,
}

impl Roster {
    /// The keys whose mailboxes presence listens on: the current one first.
    pub(super) fn listening_keys(&self) -> Vec<[u8; 32]> {
        std::iter::once(self.content_key)
            .chain(self.other_keys.iter().copied())
            .collect()
    }

    /// Whether the effective list names `device`.
    pub(super) fn names(&self, device: &[u8; 32]) -> bool {
        self.effective_devices
            .iter()
            .any(|(listed, _)| listed == device)
    }

    /// Whether the effective list names any device besides this one.
    pub(crate) fn has_peers(&self) -> bool {
        self.effective_devices.len() > 1
    }
}

/// Reads the [`Roster`] from storage; `None` while this device holds no
/// content key or no valid device list yet.
pub(crate) fn read_roster(
    replica: &crate::sync::replica::Replica,
    vault: [u8; 32],
    own: &[u8; 32],
) -> Result<Option<Roster>, PresenceError> {
    crate::storage::query::read(replica.db(), |r| {
        let vault_pubkey = crate::sync::keys::vault_pubkey(r)?.unwrap_or(vault);
        let rows = crate::sync::device_list::load_all(r)?;
        let valid = crate::sync::device_list::valid_lists(&rows, &vault_pubkey);
        let Some(effective) = crate::sync::device_list::effective(&valid) else {
            return Ok(None);
        };
        let removed: Vec<_> = effective
            .list
            .removed
            .iter()
            .map(|removed| removed.device_pubkey)
            .collect();
        // Only the effective list's removals count (FR-043): a same-generation fork that lost
        // the tie-break may remove the remaining main device, whose keys would then all look
        // unsafe.
        let Some(key) =
            crate::sync::content_keys::current_key_for_list(r, &removed, Some(&effective.hash))?
        else {
            return Ok(None);
        };
        let standing = if effective.list.removes(own) {
            Standing::Removed
        } else if effective.list.device(own).is_some() {
            Standing::Listed
        } else {
            Standing::Unlisted
        };
        let other_keys = crate::sync::content_keys::listening_keys(r, &key, OTHER_MAILBOXES)?
            .into_iter()
            .map(|key| *key)
            .collect();
        Ok(Some(Roster {
            content_key: *key.key,
            other_keys,
            list_generation: effective.list.generation,
            effective_devices: effective
                .list
                .devices
                .iter()
                .map(|d| (d.device_pubkey, d.endpoint_id))
                .collect(),
            conflicting: crate::sync::device_list::uuid_conflicts(&valid),
            settled: admission::settled(effective),
            standing,
            pending_link: !crate::sync::link::pending::load_all(r)?.is_empty(),
        }))
    })
    .map_err(|e| PresenceError::Malformed(e.to_string()))
}
