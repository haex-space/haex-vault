//! The wall clock of one backend invocation (spec 110, FR-028, research R13).
//!
//! The deadline is shared by the epoch callback, `host.call`, the database bridge and the host
//! runner, and it can move forward: a host call that waited for the user gives that time back, so
//! the guest is not charged for it. Only a forward move exists, so a reader never sees the
//! deadline go backwards.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// A deadline that can be extended. Share it as `Arc<InvocationClock>`.
#[derive(Debug)]
pub struct InvocationClock {
    /// The earlier of the creation time and the first deadline, so the offset below never
    /// goes negative.
    anchor: Instant,
    /// The deadline, in nanoseconds after `anchor`.
    offset_nanos: AtomicU64,
}

impl InvocationClock {
    pub fn new(deadline: Instant) -> Self {
        let anchor = Instant::now().min(deadline);
        Self {
            anchor,
            offset_nanos: AtomicU64::new(nanos(deadline.saturating_duration_since(anchor))),
        }
    }

    pub fn deadline(&self) -> Instant {
        self.anchor + Duration::from_nanos(self.offset_nanos.load(Ordering::Acquire))
    }

    /// Time left until the deadline, zero once it has passed.
    pub fn remaining(&self) -> Duration {
        self.deadline().saturating_duration_since(Instant::now())
    }

    pub fn expired(&self) -> bool {
        Instant::now() >= self.deadline()
    }

    /// Move the deadline forward by `by`; a sum that would overflow stops at the largest offset.
    pub fn extend(&self, by: Duration) {
        let by = nanos(by);
        let _ = self
            .offset_nanos
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |now| {
                Some(now.saturating_add(by))
            });
    }
}

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod clock_tests;
