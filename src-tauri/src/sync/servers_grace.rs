//! What the node and presence run on, decided from the server lists and the grace period of the
//! relays the person removed (spec 105, data-model.md, "Grace record" and "Relay plan").
//!
//! A pure decision: the follower ([`crate::sync::servers_follow`]) reads the lists, the record and
//! the markers, asks for the plan and applies it. Where the record and the markers are stored is
//! [`crate::sync::servers_grace_store`].

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::sync::servers::{is_iroh_relay, is_nostr_relay, ServerConfig};

/// How long a removed or switched-off relay stays in use (FR-003): 30 days.
pub(crate) const GRACE_PERIOD_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// Most entries per list the record, the Nostr set and the dial set hold.
pub(crate) const MAX_RELAYS: usize = 20;

/// The relays removed or switched off recently, as the vault stores them in `sync.servers.grace`.
///
/// `nostr` and `iroh` are the relays in use **before** the change that removed a relay of that
/// kind; empty when no relay of that kind was removed. What shows as phased out is what the
/// record names and the person's lists do not ([`Grace::phased_out`]).
// ponytail: last-writer-wins on this one key. Two devices that remove a relay at the same moment
// each write their own record and one overwrites the other, so the grace is shorter or longer
// than either asked for. Both records came from the same kind of data and the next change
// rebuilds it, so no list is ever lost; the ceiling is a relay that falls out of grace early.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Grace {
    pub started_ms: u64,
    pub ends_ms: u64,
    pub nostr: Vec<String>,
    pub iroh: Vec<String>,
}

/// The relays the record keeps that the person's lists no longer name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PhasedOut {
    pub nostr: Vec<String>,
    pub iroh: Vec<String>,
}

impl PhasedOut {
    pub(crate) fn is_empty(&self) -> bool {
        self.nostr.is_empty() && self.iroh.is_empty()
    }

    /// The phased-out relays of one kind.
    pub(crate) fn of(&self, kind: RelayKind) -> &[String] {
        match kind {
            RelayKind::Nostr => &self.nostr,
            RelayKind::Iroh => &self.iroh,
        }
    }
}

/// Which list a relay belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RelayKind {
    Nostr,
    Iroh,
}

impl Grace {
    /// The record's relays outside the effective sets of `config`.
    pub(crate) fn phased_out(&self, config: &ServerConfig) -> PhasedOut {
        let outside = |record: &[String], effective: Vec<String>| {
            record
                .iter()
                .filter(|url| !effective.contains(url))
                .cloned()
                .collect()
        };
        PhasedOut {
            nostr: outside(&self.nostr, config.effective_nostr_relays()),
            iroh: outside(&self.iroh, config.effective_iroh_relays()),
        }
    }

    /// The record without `url` of `kind`: the grace period of that one relay is over.
    pub(crate) fn without(&self, kind: RelayKind, url: &str) -> Grace {
        let mut next = self.clone();
        let list = match kind {
            RelayKind::Nostr => &mut next.nostr,
            RelayKind::Iroh => &mut next.iroh,
        };
        list.retain(|entry| entry != url);
        next
    }

    /// Whether the record still keeps a relay in use: the date has not passed, not every other
    /// device applied the lists, and a relay of it is outside the person's lists.
    pub(crate) fn is_live(&self, config: &ServerConfig, now_ms: u64, all_applied: bool) -> bool {
        now_ms < self.ends_ms && !all_applied && !self.phased_out(config).is_empty()
    }
}

/// The record after a change from `before` to `after`, or `None` when the change removes no
/// relay and the stored record stays as it is.
///
/// A relay counts as removed when it was in use before and is not any more, whether the person
/// removed it or switched it off. The record then holds the sets before the change (merged with
/// the sets of a record that has not ended) and the 30 days start again.
pub(crate) fn record_change(
    before: &ServerConfig,
    after: &ServerConfig,
    existing: Option<&Grace>,
    now_ms: u64,
) -> Option<Grace> {
    let removed = |was: Vec<String>, is: Vec<String>| was.iter().any(|url| !is.contains(url));
    let nostr_removed = removed(
        before.effective_nostr_relays(),
        after.effective_nostr_relays(),
    );
    let iroh_removed = removed(
        before.effective_iroh_relays(),
        after.effective_iroh_relays(),
    );
    if !nostr_removed && !iroh_removed {
        return None;
    }
    let active = existing.filter(|record| now_ms < record.ends_ms);
    let merged =
        |removed: bool, was: Vec<String>, kept: Option<&Vec<String>>, ok: fn(&str) -> bool| {
            let mut urls: Vec<String> = if removed { was } else { Vec::new() };
            for url in kept.into_iter().flatten() {
                if !urls.contains(url) {
                    urls.push(url.clone());
                }
            }
            urls.retain(|url| ok(url));
            urls.truncate(MAX_RELAYS);
            urls
        };
    Some(Grace {
        started_ms: now_ms,
        ends_ms: now_ms + GRACE_PERIOD_MS,
        nostr: merged(
            nostr_removed,
            before.effective_nostr_relays(),
            active.map(|record| &record.nostr),
            is_nostr_relay,
        ),
        iroh: merged(
            iroh_removed,
            before.effective_iroh_relays(),
            active.map(|record| &record.iroh),
            is_iroh_relay,
        ),
    })
}

/// The marker value of a device that runs on `config`: SHA-256 over the three stored lists, each
/// sorted and without repeats, as lowercase hex (contracts/preferences.md, "Config hash").
///
/// The inputs are the stored lists, not the effective ones, so switching a built-in server on or
/// off changes it. Devices of different app versions compare these values.
pub(crate) fn config_hash(config: &ServerConfig) -> String {
    let sorted = |urls: &[String]| {
        let mut urls = urls.to_vec();
        urls.sort();
        urls.dedup();
        urls.join("\n")
    };
    let mut hasher = Sha256::new();
    hasher.update(b"haex/sync-servers/v1");
    for list in [&config.nostr_relays, &config.iroh_relays, &config.disabled] {
        hasher.update([0u8]);
        hasher.update(sorted(list).as_bytes());
    }
    crate::sync::keys::hex(&hasher.finalize())
}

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

/// What a plan is decided from besides the lists.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PlanInputs<'a> {
    /// The record as stored, if any.
    pub grace: Option<&'a Grace>,
    /// Every other device the device list names runs on the stored lists.
    pub all_applied: bool,
    /// The endpoint found no home relay among the restricted ones for too long (research R4).
    pub home_missing: bool,
    pub now_ms: u64,
}

/// The plan for `config`.
///
/// While a record is live, the Nostr set and the dial set hold its relays besides the person's
/// own, so a device that has not applied the lists can still find this one. The endpoint's relay
/// map is limited to the relays before the change as long as one of them was removed, because the
/// home relay is the one a peer on the old list tries (research R4); `home_missing` widens it
/// again when none of those answers.
pub(crate) fn relay_plan(config: &ServerConfig, inputs: PlanInputs<'_>) -> RelayPlan {
    let effective_iroh = kept(config.effective_iroh_relays(), is_iroh_relay);
    let live = inputs
        .grace
        .filter(|record| record.is_live(config, inputs.now_ms, inputs.all_applied));
    let record_nostr = live.map(|record| &record.nostr[..]).unwrap_or_default();
    let record_iroh = live.map(|record| &record.iroh[..]).unwrap_or_default();
    let restricted = is_restricted(config, inputs);
    let kept_record_iroh = kept(record_iroh.to_vec(), is_iroh_relay);
    let iroh_map = match (restricted, inputs.home_missing) {
        (true, false) => kept_record_iroh.clone(),
        (true, true) => union(&kept_record_iroh, &effective_iroh, usize::MAX),
        (false, _) => effective_iroh.clone(),
    };
    RelayPlan {
        nostr: union(
            &kept(config.effective_nostr_relays(), is_nostr_relay),
            &kept(record_nostr.to_vec(), is_nostr_relay),
            MAX_RELAYS,
        ),
        iroh_map,
        iroh_dial: union(&effective_iroh, &kept_record_iroh, MAX_RELAYS),
    }
}

/// Whether the plan limits the endpoint to relays the person removed.
pub(crate) fn is_restricted(config: &ServerConfig, inputs: PlanInputs<'_>) -> bool {
    inputs
        .grace
        .filter(|record| record.is_live(config, inputs.now_ms, inputs.all_applied))
        .is_some_and(|record| !record.phased_out(config).iroh.is_empty())
}

/// `first` followed by what `second` adds, at most `limit` entries.
fn union(first: &[String], second: &[String], limit: usize) -> Vec<String> {
    let mut urls = first.to_vec();
    for url in second {
        if !urls.contains(url) {
            urls.push(url.clone());
        }
    }
    urls.truncate(limit);
    urls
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
