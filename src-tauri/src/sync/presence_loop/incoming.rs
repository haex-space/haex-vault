//! Acting on received meetings and admission requests, and recording what they say about listed devices.

use super::{read_roster, Roster, Standing};
use crate::sync::admission::{self, ADMISSION_KIND};
use crate::sync::home_relay;
use crate::sync::keys::DeviceKeys;
use crate::sync::presence::{mailbox_keys, now_ms, unwrap_rumor, PresenceContent, PRESENCE_KIND};
use nostr::event::Event;

/// Opens and validates a received meeting, then acts on it (contracts/
/// nostr-events.md's receiver checks): fresh, signed by a device the
/// current effective list still names with that same endpoint, and (except
/// for a still-unlisted copy checking a newer list) not from a stranger.
/// Returns whether it recorded one, i.e. whether reconnect has something
/// new to dial.
pub(crate) async fn handle_incoming(
    node: &crate::sync::endpoint::SyncNode,
    replica: &crate::sync::replica::Replica,
    keys: &DeviceKeys,
    vault: [u8; 32],
    day: u32,
    event: &Event,
) -> bool {
    let roster = match read_roster(replica, vault, &keys.device_pubkey) {
        Ok(Some(roster)) => roster,
        Ok(None) => return false,
        Err(error) => {
            log::warn!("sync: presence could not load the current state: {error}");
            return false;
        }
    };
    // The current key's mailboxes first; another one is a device that was away while the key
    // changed, or has not heard of a removal yet.
    let opened = roster
        .listening_keys()
        .iter()
        .enumerate()
        .find_map(|(index, content_key)| {
            [day, day.saturating_sub(1)].into_iter().find_map(|tag| {
                let (mb_sk, _) = mailbox_keys(content_key, tag).ok()?;
                unwrap_rumor(event, &mb_sk)
                    .ok()
                    .map(|opened| (index > 0, opened))
            })
        });
    let Some((other, (sender, kind, payload))) = opened else {
        return false;
    };
    // A removed device still holds the other keys and could speak there under a fresh device key:
    // only a listed device's meeting of a device the list names is heard in another mailbox, never
    // a request to be admitted or a claim of a newer list.
    if other && (roster.standing != Standing::Listed || !roster.names(&sender)) {
        return false;
    }
    if kind == ADMISSION_KIND {
        return handle_request(node, replica, keys, &roster, sender, &payload).await;
    }
    if kind != PRESENCE_KIND {
        return false;
    }
    let Ok(content) = serde_json::from_str::<PresenceContent>(&payload) else {
        return false;
    };
    if content.device != sender || !content.is_fresh(now_ms()) {
        return false;
    }
    // The relay delivers this device's own meetings back to it, since it
    // subscribes to the same mailbox it publishes to. One from this key at
    // another endpoint is a copy of this installation (FR-030).
    if sender == keys.device_pubkey {
        if content.endpoint != keys.endpoint_id {
            node.flag(sender, crate::sync::problems::Problem::Duplicate)
                .await;
        }
        return false;
    }
    let Some(listed_endpoint) = roster
        .effective_devices
        .iter()
        .find_map(|(device, endpoint)| (*device == sender).then_some(*endpoint))
    else {
        return note_newer_list(node, &roster, sender, &content).await;
    };
    // A listed key speaking from another endpoint, or sharing its device id
    // with another key, means two installations act as one device (R14,
    // FR-030): sync with it stops until that ends.
    if content.endpoint != listed_endpoint || roster.conflicting.contains(&sender) {
        node.flag(sender, crate::sync::problems::Problem::Duplicate)
            .await;
        return false;
    }
    record_listed(node, replica, sender, content.endpoint_addr().ok()).await
}

/// A meeting of a device this device's list does not name. It leads to no
/// connection, except one to fetch a newer list: a copy of a main device
/// enrolled itself and names itself on a list of a higher generation
/// (FR-007). Only a listed device acts on it, and never for a device the
/// list removed. Returns whether reconnect has an address to try.
pub(super) async fn note_newer_list(
    node: &crate::sync::endpoint::SyncNode,
    roster: &Roster,
    sender: [u8; 32],
    content: &PresenceContent,
) -> bool {
    if roster.standing != Standing::Listed
        || roster.settled.contains(&sender)
        || content.list_generation <= roster.list_generation
    {
        return false;
    }
    match content.endpoint_addr() {
        Ok(addr) => node.note_candidate(sender, addr),
        Err(_) => false,
    }
}

/// A request of a copy to be admitted (FR-045). A listed device keeps a
/// valid request from a device the list neither names nor removed, so it
/// reaches the main devices with the next sync. A request from a device the
/// list names by now (it was admitted and has not heard yet) is presence: it
/// says where to dial it. Returns whether reconnect has an address to try.
pub(super) async fn handle_request(
    node: &crate::sync::endpoint::SyncNode,
    replica: &crate::sync::replica::Replica,
    keys: &DeviceKeys,
    roster: &Roster,
    sender: [u8; 32],
    payload: &str,
) -> bool {
    if sender == keys.device_pubkey || roster.standing != Standing::Listed {
        return false;
    }
    let Ok(content) = serde_json::from_str::<admission::Content>(payload) else {
        return false;
    };
    let Some(request) = content.request(&sender, now_ms()) else {
        return false;
    };
    if let Some((_, listed_endpoint)) = roster
        .effective_devices
        .iter()
        .find(|(device, _)| *device == sender)
    {
        if *listed_endpoint != request.endpoint || roster.conflicting.contains(&sender) {
            return false;
        }
        return record_listed(node, replica, sender, content.endpoint_addr()).await;
    }
    if roster.settled.contains(&sender) {
        return false;
    }
    let now = now_ms();
    let settled = roster.settled.clone();
    let kept = replica.db().write(|tx| {
        let changed = admission::store(tx, &request)?;
        if changed {
            admission::sweep(tx, now, &settled)?;
        }
        Ok(changed)
    });
    match kept {
        Ok(true) => {
            // This write does not go through `VaultDb`, so it never reaches
            // the gate's sync-notify signal: tell the sessions and the view.
            node.local_changed();
            node.announce_devices_changed();
        }
        Ok(false) => {}
        Err(error) => log::warn!("sync: keeping an admission request failed: {error}"),
    }
    false
}

/// Records that a listed device was heard of just now, at `addr`, so
/// reconnect can dial it. Returns whether it recorded.
pub(super) async fn record_listed(
    node: &crate::sync::endpoint::SyncNode,
    replica: &crate::sync::replica::Replica,
    sender: [u8; 32],
    addr: Option<iroh::EndpointAddr>,
) -> bool {
    if let Some(addr) = &addr {
        node.note_presence(addr.clone()).await;
    }
    let write_result = replica
        .db()
        .write(|tx| home_relay::record_device(tx, &sender, now_ms(), addr.as_ref()));
    match write_result {
        // A renewed own card is a change the sessions have to carry on.
        Ok(card_renewed) => {
            if card_renewed {
                node.local_changed();
            }
        }
        Err(error) => {
            log::warn!("sync: recording presence for a device failed: {error}");
            return false;
        }
    }
    // This write does not go through `VaultDb`, so it never reaches the
    // gate's sync-notify signal (spec 024, FR-010): the caller nudges
    // reconnect directly instead of leaving it to its own periodic tick.
    true
}

/// Records this device's own address, so the own card names its home relay as it does for every
/// other device; the sessions are told when that renewed the card.
pub(super) fn note_own_address(
    node: &crate::sync::endpoint::SyncNode,
    replica: &crate::sync::replica::Replica,
    keys: &DeviceKeys,
) {
    match home_relay::note_own(replica, &keys.device_pubkey, &node.addr()) {
        Ok(true) => node.local_changed(),
        Ok(false) => {}
        Err(error) => log::warn!("sync: recording this device's own address failed: {error}"),
    }
}
