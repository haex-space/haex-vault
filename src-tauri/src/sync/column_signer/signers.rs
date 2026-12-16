//! The device keys a vault trusts, taken from its effective device list. Part of [`super`].

use std::cmp::Ordering;
use std::collections::HashMap;

use haex_crdt::compare_hlc_strings;

use crate::storage::query::Query;
use crate::sync::device_list::{self, DeviceList, StoredList};
use crate::sync::keys;

/// How far a device key is trusted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signer {
    /// A device of the vault.
    Trusted,
    /// A removed device: its changes count up to `limit_hlc`.
    Removed { limit_hlc: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SignerIdentity {
    device_uuid: uuid::Uuid,
    trust: Signer,
}

/// Device key → the device it represents and how far it is trusted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Signers(HashMap<[u8; 32], SignerIdentity>);

impl Signers {
    /// The devices and removed devices of `list`. A key removed twice keeps its lowest limit.
    pub fn from_list(list: &DeviceList) -> Self {
        let mut signers: HashMap<[u8; 32], SignerIdentity> = list
            .devices
            .iter()
            .map(|device| {
                (
                    device.device_pubkey,
                    SignerIdentity {
                        device_uuid: device.vault_device_uuid,
                        trust: Signer::Trusted,
                    },
                )
            })
            .collect();
        for removed in &list.removed {
            let lower = match signers.get(&removed.device_pubkey) {
                Some(SignerIdentity {
                    trust: Signer::Removed { limit_hlc },
                    ..
                }) => compare_hlc_strings(&removed.limit_hlc, limit_hlc) == Ordering::Less,
                _ => true,
            };
            if lower {
                signers.insert(
                    removed.device_pubkey,
                    SignerIdentity {
                        device_uuid: removed.vault_device_uuid,
                        trust: Signer::Removed {
                            limit_hlc: removed.limit_hlc.clone(),
                        },
                    },
                );
            }
        }
        Self(signers)
    }

    /// These signers, and `own` as trusted unless a list already says otherwise.
    pub fn with_own(mut self, own: [u8; 32], device_uuid: uuid::Uuid) -> Self {
        self.0.entry(own).or_insert(SignerIdentity {
            device_uuid,
            trust: Signer::Trusted,
        });
        self
    }

    /// How far `pubkey` is trusted; `None` for a key no list names.
    pub fn get(&self, pubkey: &[u8; 32]) -> Option<&Signer> {
        self.0.get(pubkey).map(|identity| &identity.trust)
    }

    /// The vault device UUID bound to `pubkey` by the effective device list.
    pub fn device_uuid(&self, pubkey: &[u8; 32]) -> Option<uuid::Uuid> {
        self.0.get(pubkey).map(|identity| identity.device_uuid)
    }

    /// How far the device identified by `device_uuid` is trusted; `None` when no effective list
    /// names that author.
    pub fn for_device_uuid(&self, device_uuid: uuid::Uuid) -> Option<&Signer> {
        self.0
            .values()
            .find(|identity| identity.device_uuid == device_uuid)
            .map(|identity| &identity.trust)
    }

    /// How many keys are known.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no key is known.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the list removes a device.
    pub fn any_removed(&self) -> bool {
        self.0
            .values()
            .any(|identity| matches!(identity.trust, Signer::Removed { .. }))
    }
}

/// The signers of the effective list in `q`; `None` while the store has no vault key or no
/// valid list.
pub(super) fn from_store(q: &mut impl Query) -> haex_crdt::Result<Option<Signers>> {
    let Some(vault) = keys::vault_pubkey(q)? else {
        return Ok(None);
    };
    Ok(from_lists(&device_list::load_all(q)?, &vault))
}

/// The signers of the effective one of `lists`, checked against `vault`.
pub(super) fn from_lists(lists: &[StoredList], vault: &[u8; 32]) -> Option<Signers> {
    let valid = device_list::valid_lists(lists, vault);
    device_list::effective(&valid).map(|signed| Signers::from_list(&signed.list))
}
