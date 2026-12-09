//! What the consent script and the page report to a session: closed pop-ups, declined banners and refused fullscreen.

use super::super::marker::Signal;
use super::Session;
use std::sync::atomic::Ordering;

impl Session {
    /// Notes a tab a page opened that closed itself (an advertisement the filters blocked).
    pub(in super::super) fn popup_closed(&self) {
        self.popups_closed.fetch_add(1, Ordering::Relaxed);
    }

    /// Notes what the consent script found: a declined banner, one it could not decline (which
    /// does not replace a declined one), or a consent wall (which says more than "open", and does
    /// not replace a declined one either).
    pub(super) fn note_consent(&self, signal: Signal) {
        match signal {
            Signal::ConsentDeclined => self.consent.store(1, Ordering::Release),
            Signal::ConsentOpen => {
                let _ = self
                    .consent
                    .compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire);
            }
            Signal::ConsentWall => {
                // Not `fetch_update`: the toolchain of CI renames it to `try_update`, and a
                // compare-and-swap loop reads the same on every version.
                let mut now = self.consent.load(Ordering::Acquire);
                while now != 1 {
                    match self.consent.compare_exchange_weak(
                        now,
                        3,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    ) {
                        Ok(_) => break,
                        Err(seen) => now = seen,
                    }
                }
            }
            _ => {}
        }
    }

    /// What the consent script found since the last result, for the agent: `declined` once the
    /// optional cookies of a banner were declined, `open` for a banner it could not decline, `wall`
    /// for a page that takes no choice without a consent that is not optional (or a subscription).
    pub(in super::super) fn take_consent(&self) -> Option<&'static str> {
        match self.consent.swap(0, Ordering::Acquire) {
            1 => Some("declined"),
            2 => Some("open"),
            3 => Some("wall"),
            _ => None,
        }
    }

    /// How many such tabs closed since the last result.
    pub(in super::super) fn take_popups_closed(&self) -> u32 {
        self.popups_closed.swap(0, Ordering::Relaxed)
    }

    /// Whether a page went fullscreen since the last result; reading it clears it.
    pub(in super::super) fn take_fullscreen_refused(&self) -> bool {
        self.fullscreen_refused.swap(false, Ordering::Acquire)
    }
}
