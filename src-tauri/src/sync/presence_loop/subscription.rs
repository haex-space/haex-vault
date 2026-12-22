//! What presence listens to: the day's mailboxes of the content keys this device holds.

use zeroize::Zeroizing;

use super::read_roster;
use crate::sync::keys::DeviceKeys;
use crate::sync::presence::{mailbox_keys, PresenceError};

/// What this device listens to: the day and the content keys whose mailboxes it is subscribed to, the
/// current key first.
pub(super) type Subscription = (u32, Vec<Zeroizing<[u8; 32]>>);

/// Brings the subscription in line with the day and the keys this device holds now.
pub(super) async fn refresh_subscription(
    client: &nostr_sdk::client::Client,
    replica: &crate::sync::replica::Replica,
    vault: [u8; 32],
    keys: &DeviceKeys,
    day: u32,
    subscribed: &mut Option<Subscription>,
) {
    let wanted = match held_mailbox_keys(replica, vault, &keys.device_pubkey) {
        Ok(held) => held.map(|held| (day, held)),
        Err(error) => {
            log::warn!("sync: presence mailbox could not be read: {error}");
            None
        }
    };
    if *subscribed == wanted {
        return;
    }
    match resubscribe(client, replica, vault, keys, day).await {
        Ok(held) => *subscribed = held.map(|held| (day, held)),
        Err(error) => {
            log::warn!("sync: presence subscription failed, retrying next tick: {error}");
        }
    }
}

/// Subscribes to today's and yesterday's mailbox of every content key this device holds, replacing any
/// earlier subscription (contracts/nostr-events.md: no `since`, renewed on day rollover). Returns the
/// keys, the current one first.
///
/// Not only the current key: a device that was away while the key was replaced still sits at the old
/// mailbox and only learns the new key by syncing, which it can only do once someone has found it
/// there. Listening on the older mailboxes too lets the others find it; it is what they dial.
pub(super) async fn resubscribe(
    client: &nostr_sdk::client::Client,
    replica: &crate::sync::replica::Replica,
    vault: [u8; 32],
    keys: &DeviceKeys,
    day: u32,
) -> Result<Option<Vec<Zeroizing<[u8; 32]>>>, PresenceError> {
    let Some(roster) = read_roster(replica, vault, &keys.device_pubkey)? else {
        let _ = client.unsubscribe_all().await;
        return Ok(None);
    };
    let content_keys = roster.listening_keys();
    let mut mailboxes = Vec::with_capacity(content_keys.len() * 2);
    for key in &content_keys {
        for day in [day, day.saturating_sub(1)] {
            mailboxes.push(mailbox_keys(key, day)?.1);
        }
    }
    let _ = client.unsubscribe_all().await;
    let filter = nostr::filter::Filter::new()
        .kind(crate::sync::presence::GIFT_WRAP_KIND)
        .pubkeys(mailboxes);
    client
        .subscribe(filter)
        .await
        .map_err(|e| PresenceError::Crypto(e.to_string()))?;
    Ok(Some(content_keys))
}

/// The content keys whose mailboxes this device listens to, the current one first. The current key can
/// change when a list removes a device that held the newest key, so list changes must also refresh
/// presence subscriptions, not only republish presence.
pub(super) fn held_mailbox_keys(
    replica: &crate::sync::replica::Replica,
    vault: [u8; 32],
    own: &[u8; 32],
) -> Result<Option<Vec<Zeroizing<[u8; 32]>>>, PresenceError> {
    Ok(read_roster(replica, vault, own)?.map(|roster| roster.listening_keys()))
}
