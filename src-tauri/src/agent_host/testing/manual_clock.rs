//! A clock the test moves, forwards and back (research R2). The chat's `TestClock` only moves
//! forward; the edge case "the host's clock jumps backwards" needs both.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use crate::agent_host::protocol::clock::Clock;

#[derive(Clone)]
pub(crate) struct ManualClock(Arc<AtomicI64>);

impl ManualClock {
    pub(crate) fn new(start_ms: i64) -> Self {
        Self(Arc::new(AtomicI64::new(start_ms)))
    }

    pub(crate) fn now(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }

    /// Moves the clock by `ms`; a negative number moves it back.
    pub(crate) fn advance(&self, ms: i64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }

    pub(crate) fn set(&self, ms: i64) {
        self.0.store(ms, Ordering::SeqCst);
    }

    /// The clock for the code under test; it follows this one live.
    pub(crate) fn clock(&self) -> Clock {
        let this = self.clone();
        Arc::new(move || this.now())
    }
}

#[cfg(test)]
#[path = "manual_clock_tests.rs"]
mod tests;
