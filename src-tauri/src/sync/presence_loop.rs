//! The presence loop of an open vault (spec 024, FR-007, FR-008, FR-010,
//! FR-044, FR-045, contracts/nostr-events.md).
//!
//! [`run`] connects to the Nostr relays, listens on today's and yesterday's
//! mailbox and sends what this device has to say there:
//!
//! - a listed device with at least one peer sends its presence (kind 24100);
//! - a device the list does not name yet, a copy of a linked device's vault
//!   file, sends a signed request to be admitted (kind 24101,
//!   [`crate::sync::admission`]) until a main device admits it;
//! - a removed device, and a device whose list names only itself, send
//!   nothing.
//!
//! What arrives is checked before anything else happens: a presence meeting
//! from a listed device is recorded and dialed; one from an unknown device
//! that claims a newer device list is dialed once, to fetch that list (a copy
//! of a main device enrolled itself, FR-007); a request from an unknown
//! device is kept for the main devices to decide on.

use nostr::event::Event;
use nostr::key::PublicKey;

use crate::sync::admission::{self, ADMISSION_KIND};
use crate::sync::keys::DeviceKeys;
use crate::sync::presence::{
    build, mailbox_keys, now_ms, wrap_payload, PresenceContent, PresenceError,
};
use iroh::RelayUrl;

mod incoming;
mod roster;
mod subscription;

pub(crate) use incoming::handle_incoming;
use incoming::note_own_address;
pub(crate) use roster::{read_roster, Roster, Standing};
use subscription::{refresh_subscription, Subscription};

/// How often this device republishes its own presence, absent an address
/// change (contracts/nostr-events.md).
const PUBLISH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);
/// How long presence waits for its relays before it goes on without them
/// (Constitution VII: a slow or dead relay never blocks the others). The
/// relays keep connecting, and reconnecting, in the background.
const RELAY_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
/// A request to be admitted that has waited this long gets a new time, so a
/// copy left running does not let its request go stale (R20: 30 days).
const REQUEST_RENEWAL_MS: u64 = 7 * 24 * 60 * 60 * 1000;
// ponytail: listens on the mailboxes of the 4 newest lower key generations (and of up to 4 higher
// ones skipped for a removed recipient). Ceiling: a device that missed more key changes than that is
// not heard and has to be dialed from a stored address or linked again. Upgrade path: raise it; each
// key adds two `p` values to the one subscription.
/// How many other content keys presence also listens with on either side of the current one.
const OTHER_MAILBOXES: usize = 4;

/// Runs presence for as long as this device's session lasts: connects to
/// the Nostr-Relays in `relays` (and follows it when the lists change, spec 105), subscribes to today's and yesterday's mailbox, publishes
/// this device's own reachability on the contract's cadence — and also
/// right away whenever `changed` fires, so a device list this session just
/// issued (linking, removing) does not wait out the rest of the 60 s tick
/// — and feeds every fresh, authenticated meeting it receives into `node`'s
/// address book and `device_presence_no_sync`, then wakes `wakeups.reconnect`
/// so the caller's reconnect loop dials it (dialing here would stall presence
/// for as long as an offline device's dial takes). Returns only if the relay
/// client itself ends; the caller races this against its own cancellation.
pub async fn run(
    node: &crate::sync::endpoint::SyncNode,
    replica: &crate::sync::replica::Replica,
    keys: &DeviceKeys,
    vault: [u8; 32],
    mut relays: tokio::sync::watch::Receiver<Vec<String>>,
    mut changed: tokio::sync::watch::Receiver<u64>,
    wakeups: &crate::sync::resume::Wakeups,
) {
    use futures::StreamExt;

    crate::sync::presence::ensure_crypto_provider();
    let client = nostr_sdk::client::Client::new();
    let mut relay_urls = relays.borrow_and_update().clone();
    let mut relays_open = true;
    for url in &relay_urls {
        if let Err(error) = client.add_relay(url.as_str()).await {
            log::warn!("sync: presence relay {url} is not a valid URL: {error}");
        }
    }
    // Unlike `try_connect_relay`, `connect` keeps a relay that is down right
    // now (e.g. the device opened the vault offline) reconnecting in the
    // background, and each reconnect renews the subscription (FR-010).
    client.connect().and_wait(RELAY_CONNECT_TIMEOUT).await;

    let mut notifications = client.notifications();
    let mut publish_tick = tokio::time::interval(PUBLISH_INTERVAL);
    // The relay usually connects after the first presence went out, which then names only direct
    // addresses: a device behind a NAT (a phone) is reachable only through its relay, so a new
    // relay is told at once instead of on the next tick (spec 043).
    let mut addr_changes = Box::pin(node.addr_changes());
    let mut announced_relay = node.addr().relay_urls().next().cloned();
    note_own_address(node, replica, keys);
    let mut subscribed: Option<Subscription> = None;
    let mut asking_since = now_ms();

    loop {
        let day = crate::sync::presence::day_tag_now();
        refresh_subscription(&client, replica, vault, keys, day, &mut subscribed).await;
        if now_ms().saturating_sub(asking_since) > REQUEST_RENEWAL_MS {
            asking_since = now_ms();
        }

        tokio::select! {
            _ = publish_tick.tick() => {
                if let Err(error) =
                    publish_own(&client, node, replica, keys, vault, day, asking_since).await
                {
                    log::warn!("sync: publishing presence failed: {error}");
                }
            }
            result = changed.changed() => {
                if result.is_err() {
                    return;
                }
                refresh_subscription(&client, replica, vault, keys, day, &mut subscribed).await;
                if let Err(error) =
                    publish_own(&client, node, replica, keys, vault, day, asking_since).await
                {
                    log::warn!("sync: publishing presence failed: {error}");
                }
            }
            // The Nostr-Relay lists changed (this device's settings, or a list that arrived by
            // sync, spec 105): move the client over, then listen and publish on the new set.
            result = relays.changed(), if relays_open => {
                if result.is_err() {
                    relays_open = false;
                    continue;
                }
                let want = relays.borrow_and_update().clone();
                crate::sync::presence_relays::apply(
                    &client,
                    &relay_urls,
                    &want,
                    RELAY_CONNECT_TIMEOUT,
                )
                .await;
                relay_urls = want;
                subscribed = None;
                refresh_subscription(&client, replica, vault, keys, day, &mut subscribed).await;
                if let Err(error) =
                    publish_own(&client, node, replica, keys, vault, day, asking_since).await
                {
                    log::warn!("sync: publishing presence failed: {error}");
                }
            }
            // The app came back or the network changed (spec 043, research R5): the relay sockets
            // may be dead without having noticed. New connections, a new subscription, and this
            // device's presence at once, so the others dial it now.
            _ = wakeups.relays.notified() => {
                client.disconnect().await;
                client.connect().and_wait(RELAY_CONNECT_TIMEOUT).await;
                subscribed = None;
                refresh_subscription(&client, replica, vault, keys, day, &mut subscribed).await;
                if let Err(error) =
                    publish_own(&client, node, replica, keys, vault, day, asking_since).await
                {
                    log::warn!("sync: publishing presence failed: {error}");
                }
            }
            Some(addr) = addr_changes.next() => {
                let relay = addr.relay_urls().next().cloned();
                if relay != announced_relay {
                    announced_relay = relay;
                    note_own_address(node, replica, keys);
                    if let Err(error) =
                        publish_own(&client, node, replica, keys, vault, day, asking_since).await
                    {
                        log::warn!("sync: publishing presence failed: {error}");
                    }
                }
            }
            notification = notifications.next() => {
                let Some(notification) = notification else { break };
                if let nostr_sdk::client::ClientNotification::Event { event, .. } = notification {
                    if handle_incoming(node, replica, keys, vault, day, &event).await {
                        wakeups.reconnect.notify_one();
                    }
                }
            }
        }
    }
}

/// Publishes what this device has to say (see the module docs): presence,
/// or a request to be admitted, or nothing. `asking_since` is the time of
/// this device's request.
async fn publish_own(
    client: &nostr_sdk::client::Client,
    node: &crate::sync::endpoint::SyncNode,
    replica: &crate::sync::replica::Replica,
    keys: &DeviceKeys,
    vault: [u8; 32],
    day: u32,
    asking_since: u64,
) -> Result<(), PresenceError> {
    let Some(roster) = read_roster(replica, vault, &keys.device_pubkey)? else {
        return Ok(());
    };
    let (_, mb_pk) = mailbox_keys(&roster.content_key, day)?;
    let event = match roster.standing {
        Standing::Removed => return Ok(()),
        // FR-007: a one-device vault only listens.
        Standing::Listed if !roster.has_peers() => return Ok(()),
        Standing::Listed => {
            let addr = node.addr();
            let content = PresenceContent::own(
                keys.device_pubkey,
                keys.endpoint_id,
                addr.relay_urls().next().map(RelayUrl::to_string),
                addr.ip_addrs().copied().collect(),
                roster.list_generation,
            );
            build(keys, &content, &mb_pk)?
        }
        // A device that is being linked is named by a list within moments.
        Standing::Unlisted if roster.pending_link => return Ok(()),
        Standing::Unlisted => request_event(node, replica, keys, &mb_pk, asking_since)?,
    };
    client
        .send_event(&event)
        .await
        .map_err(|e| PresenceError::Crypto(e.to_string()))?;
    Ok(())
}

/// The gift-wrapped request of this device to be admitted (FR-044).
fn request_event(
    node: &crate::sync::endpoint::SyncNode,
    replica: &crate::sync::replica::Replica,
    keys: &DeviceKeys,
    mb_pk: &PublicKey,
    asking_since: u64,
) -> Result<Event, PresenceError> {
    let uuid = replica.db().device_id();
    let malformed = |e: String| PresenceError::Malformed(e);
    let name = crate::storage::query::read(replica.db(), |r| admission::own_name(r, uuid))
        .map_err(|e| malformed(e.to_string()))?;
    let request = admission::Request::sign(keys, uuid, name, asking_since)
        .map_err(|e| malformed(e.to_string()))?;
    let json = serde_json::to_string(&admission::Content::new(&request, &node.addr()))
        .map_err(|e| malformed(e.to_string()))?;
    wrap_payload(ADMISSION_KIND, &keys.device_secret, &json, mb_pk)
}

#[cfg(test)]
#[path = "presence_loop_relay_tests.rs"]
mod relay_tests;
#[cfg(test)]
#[path = "presence_loop_request_tests.rs"]
mod request_tests;
#[cfg(test)]
#[path = "presence_loop_tests.rs"]
mod tests;
