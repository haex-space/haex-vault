//! Brings the Nostr-Relays of a running presence client in line with the lists (spec 105, research
//! R8): a changed list applies at once, not at the next vault open.

use std::time::Duration;

use nostr::types::RelayUrl;
use nostr_sdk::client::Client;

/// What to add to and remove from `have` to reach `want`. Order does not matter and an entry named
/// twice is added once.
pub(crate) fn diff(have: &[String], want: &[String]) -> (Vec<String>, Vec<String>) {
    let mut add: Vec<String> = Vec::new();
    for url in want {
        if !have.iter().any(|existing| same_relay(existing, url))
            && !add.iter().any(|existing| same_relay(existing, url))
        {
            add.push(url.clone());
        }
    }
    let remove = have
        .iter()
        .filter(|url| !want.iter().any(|wanted| same_relay(url, wanted)))
        .cloned()
        .collect();
    (add, remove)
}

fn same_relay(left: &str, right: &str) -> bool {
    match (RelayUrl::parse(left), RelayUrl::parse(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

/// Moves `client` from the relays `have` to the relays `want`: the ones that left are dropped, the
/// new ones are added and connected, waiting at most `connect_timeout` (a relay that is down keeps
/// reconnecting in the background and never blocks the others, Constitution VII). An address the
/// client rejects is logged and skipped.
pub(crate) async fn apply(
    client: &Client,
    have: &[String],
    want: &[String],
    connect_timeout: Duration,
) {
    let (add, remove) = diff(have, want);
    for url in &remove {
        if let Err(error) = client.remove_relay(url.as_str()).force().await {
            log::warn!("sync: presence relay {url} could not be removed: {error}");
        }
    }
    let mut added = false;
    for url in &add {
        match client.add_relay(url.as_str()).await {
            Ok(_) => added = true,
            Err(error) => log::warn!("sync: presence relay {url} is not a valid URL: {error}"),
        }
    }
    if added {
        client.connect().and_wait(connect_timeout).await;
    }
}

#[cfg(test)]
#[path = "presence_relays_tests.rs"]
mod tests;
