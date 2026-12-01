//! What the node and presence run on, decided from the server lists (spec 105, data-model.md,
//! "Relay plan").
//!
//! A pure decision: the follower ([`crate::sync::servers_follow`]) reads the lists, asks for the
//! plan and applies it. The grace period for removed relays extends this plan in a later change;
//! today the plan is the person's own choice, with the addresses that are no server of their kind
//! left out.

use crate::sync::servers::{is_iroh_relay, is_nostr_relay, ServerConfig};

/// The relays the device runs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RelayPlan {
    /// The Nostr-Relays presence publishes to and listens on.
    pub nostr: Vec<String>,
    /// The iroh-Relays the endpoint may pick its home relay from.
    pub iroh_map: Vec<String>,
    /// The iroh-Relays every sync dial names besides the peer's address (research R1, R2).
    pub iroh_dial: Vec<String>,
}

/// The plan for `config`: the relays in use, without any address that is no server of its kind.
pub(crate) fn relay_plan(config: &ServerConfig) -> RelayPlan {
    let iroh = kept(config.effective_iroh_relays(), is_iroh_relay);
    RelayPlan {
        nostr: kept(config.effective_nostr_relays(), is_nostr_relay),
        iroh_map: iroh.clone(),
        iroh_dial: iroh,
    }
}

fn kept(urls: Vec<String>, is_server: impl Fn(&str) -> bool) -> Vec<String> {
    urls.into_iter()
        .filter(|url| {
            let ok = is_server(url);
            if !ok {
                log::warn!("sync: {url:?} is not a server of its kind, leaving it out");
            }
            ok
        })
        .collect()
}

#[cfg(test)]
#[path = "servers_grace_tests.rs"]
mod tests;
