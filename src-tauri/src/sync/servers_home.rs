//! Whether the endpoint has found a home relay among the relays it is limited to (spec 105,
//! research R4, "Guard when the old set is dead").
//!
//! While a grace period limits the endpoint to the relays before a change, those relays may all be
//! gone: the person often replaces a list because its relays are blocked. Without a home relay
//! the device could not be reached through any relay for up to 30 days, so after
//! [`HOME_MISSING_AFTER`] without one the follower widens the map to the new relays too, and goes
//! back to the limited map only when an old relay is the home relay again.

use std::time::{Duration, Instant};

use iroh::RelayUrl;

use crate::sync::servers::pretty;

/// How long the endpoint may have no home relay while limited before the map is widened.
pub(crate) const HOME_MISSING_AFTER: Duration = Duration::from_secs(60);

/// How often a limited endpoint is looked at: the home relay changes without a wake.
const POLL: Duration = Duration::from_secs(15);

/// What the follower remembers between two looks at the endpoint.
#[derive(Debug, Default)]
pub(crate) struct HomeWatch {
    /// Since when the limited endpoint has had no home relay.
    homeless_since: Option<Instant>,
    /// The map is widened.
    missing: bool,
    /// The last look found the endpoint limited.
    limited: bool,
}

impl HomeWatch {
    /// Takes the state of the endpoint and returns whether the map is widened now.
    ///
    /// `limited`: the plan limits the endpoint to relays the person removed; `old` are those
    /// relays; `home` is the relay the endpoint is connected to as its home relay, if any.
    pub(crate) fn update(
        &mut self,
        now: Instant,
        limited: bool,
        old: &[RelayUrl],
        home: Option<&RelayUrl>,
    ) -> bool {
        self.limited = limited;
        if !limited {
            *self = Self::default();
            return false;
        }
        if self.missing {
            // Back to the limited map once an old relay is the home relay again.
            if home.is_some_and(|home| old.iter().any(|old| pretty(old) == pretty(home))) {
                *self = Self {
                    limited,
                    ..Self::default()
                };
            }
            return self.missing;
        }
        if home.is_some() {
            self.homeless_since = None;
            return false;
        }
        let since = *self.homeless_since.get_or_insert(now);
        if now.duration_since(since) >= HOME_MISSING_AFTER {
            self.missing = true;
        }
        self.missing
    }

    /// How long until the endpoint is looked at again: the homeless wait when it is running,
    /// else a short poll while limited; `None` while it is not limited.
    pub(crate) fn pending(&self, now: Instant) -> Option<Duration> {
        if !self.limited {
            return None;
        }
        let left = self
            .homeless_since
            .filter(|_| !self.missing)
            .map(|since| (since + HOME_MISSING_AFTER).saturating_duration_since(now));
        Some(left.map_or(POLL, |left| left.min(POLL)))
    }
}

#[cfg(test)]
#[path = "servers_home_tests.rs"]
mod tests;
