//! Own-device sync (spec 024): vault identity, device keys, device list,
//! content keys, the exchange of changes by progress per origin, and the
//! per-session sync service. The transport follows with user story 1.

pub mod admission;
pub mod change;
pub mod commands;
pub mod content_keys;
pub mod device_list;
pub mod device_view;
pub mod endpoint;
pub mod envelopes;
pub mod events;
pub mod foreign_auth;
pub mod genesis;
pub mod gift_wrap;
pub mod handshake;
pub(crate) mod home_relay;
pub mod inbound;
pub mod keys;
pub mod link;
pub mod outbound;
pub mod peer_schema;
pub mod presence;
pub mod presence_loop;
pub(crate) mod presence_relays;
pub mod problems;
pub mod progress;
pub mod registry;
pub mod removal;
pub mod replica;
pub mod resume;
pub mod resync;
pub mod seen;
pub mod servers;
pub(crate) mod servers_follow;
pub(crate) mod servers_grace;
mod service;
mod service_protocols;
pub mod session;
pub mod signing;
pub mod wire;

pub use service::{start_for_active_instance, SyncService};

/// Reconnects to the devices of the vault this session is not connected to (spec 024, FR-010):
/// after a drop, a network change, or simply having just learned of a device. Best-effort: a
/// device still unreachable is left for the next call, never treated as an error.
///
/// Every device the effective list names is dialed, at the address presence stored for it, or,
/// when presence never reported one (spec 105), at its endpoint id from the list; the node adds
/// the relays of the iroh list to the dial.
pub fn reconnect_missing(node: &endpoint::SyncNode, replica: &replica::Replica) {
    let rows = match crate::storage::query::read(replica.db(), |r| presence::load_all(r)) {
        Ok(rows) => rows,
        Err(error) => {
            log::warn!("sync: reconnect could not read presence: {error}");
            return;
        }
    };
    let listed: Vec<([u8; 32], [u8; 32])> = match crate::storage::query::read(replica.db(), |r| {
        let vault = keys::vault_pubkey(r)?.unwrap_or([0; 32]);
        let valid = device_list::valid_lists(&device_list::load_all(r)?, &vault);
        Ok(device_list::effective(&valid)
            .map(|e| {
                e.list
                    .devices
                    .iter()
                    .map(|d| (d.device_pubkey, d.endpoint_id))
                    .collect()
            })
            .unwrap_or_default())
    }) {
        Ok(listed) => listed,
        Err(error) => {
            log::warn!("sync: reconnect could not read the device list: {error}");
            return;
        }
    };
    let connected: std::collections::HashSet<[u8; 32]> = node.connected().into_iter().collect();
    for addr in dial_targets(&listed, &rows, &node.device_pubkey(), &connected) {
        node.dial(addr);
    }
    // A device the list does not name yet announced a newer list: one dial
    // fetches it, and the handshake then decides (FR-007).
    for addr in node.take_candidates() {
        node.dial(addr);
    }
}

/// The addresses to dial: each listed device that is not this one and not connected, at its
/// stored address or, without one, at its endpoint id. A device whose listed endpoint is no valid
/// key cannot be dialed and is left out.
fn dial_targets(
    listed: &[([u8; 32], [u8; 32])],
    rows: &[presence::StoredPresence],
    own: &[u8; 32],
    connected: &std::collections::HashSet<[u8; 32]>,
) -> Vec<iroh::EndpointAddr> {
    listed
        .iter()
        .filter(|(device, _)| device != own && !connected.contains(device))
        .filter_map(|(device, endpoint)| {
            let stored = rows
                .iter()
                .find(|row| row.device_pubkey == *device)
                .and_then(|row| row.endpoint_addr.clone());
            stored.or_else(|| {
                iroh::EndpointId::from_bytes(endpoint)
                    .ok()
                    .map(iroh::EndpointAddr::new)
            })
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod test_support;

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;

#[cfg(test)]
mod labels_tests;

#[cfg(test)]
#[path = "large_preference_tests.rs"]
mod large_preference_tests;

#[cfg(test)]
#[path = "icon_set_sync_tests.rs"]
mod icon_set_sync_tests;
