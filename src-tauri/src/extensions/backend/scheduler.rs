//! How many invocations run and wait (spec 110, FR-018, SC-009, research R5).
//!
//! A call asks for a [`Slot`]. It gets one at once when the device and its extension have room
//! and nobody waits for it; otherwise it waits in a short queue, first in first out per
//! extension and round robin across extensions, so one extension cannot starve another. A full
//! queue, a waiting place used up by the extension, a deadline that passes and the end of the
//! queue by a cancel all answer at once: `Busy` or `Cancelled`, never silence.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::error::InvocationError;
use super::limits::QueueBounds;
use crate::locks::lock_or_recover;

/// How often a waiter looks at its cancel flag, when nothing wakes it earlier.
const POLL: Duration = Duration::from_millis(10);

#[derive(Default)]
struct State {
    running: usize,
    running_by: HashMap<Uuid, usize>,
    /// Waiters, oldest first, as `(ticket, extension)`.
    waiting: VecDeque<(u64, Uuid)>,
    /// Extensions that have waiters, in the order they are served; one that was served goes to
    /// the back.
    rotation: Vec<Uuid>,
    next_ticket: u64,
}

pub struct Scheduler {
    bounds: QueueBounds,
    state: Mutex<State>,
    changed: Condvar,
    accepted: AtomicUsize,
}

/// A place to run in. Dropping it frees the place and wakes the waiters.
pub struct Slot<'a> {
    scheduler: &'a Scheduler,
    extension: Uuid,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        let mut state = self.scheduler.state();
        state.running -= 1;
        if let Some(count) = state.running_by.get_mut(&self.extension) {
            *count -= 1;
            if *count == 0 {
                state.running_by.remove(&self.extension);
            }
        }
        drop(state);
        self.scheduler.changed.notify_all();
    }
}

impl Scheduler {
    pub fn new(bounds: QueueBounds) -> Self {
        Self {
            bounds,
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            accepted: AtomicUsize::new(0),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock_or_recover(&self.state)
    }

    /// How many calls got a place to run; for tests.
    pub fn accepted(&self) -> usize {
        self.accepted.load(Ordering::Acquire)
    }

    fn has_room(&self, state: &State, extension: Uuid) -> bool {
        state.running < self.bounds.running_device
            && state.running_by.get(&extension).copied().unwrap_or(0)
                < self.bounds.running_per_extension
    }

    /// The ticket that is served next: the oldest waiter of the first extension in the rotation
    /// that has room, provided the device has room.
    fn next_ticket(&self, state: &State) -> Option<u64> {
        if state.running >= self.bounds.running_device {
            return None;
        }
        let extension = state.rotation.iter().copied().find(|extension| {
            state.running_by.get(extension).copied().unwrap_or(0)
                < self.bounds.running_per_extension
        })?;
        state
            .waiting
            .iter()
            .find(|(_, waiting)| *waiting == extension)
            .map(|(ticket, _)| *ticket)
    }

    fn start(&self, state: &mut State, extension: Uuid) {
        state.running += 1;
        *state.running_by.entry(extension).or_default() += 1;
        self.accepted.fetch_add(1, Ordering::AcqRel);
    }

    fn leave_queue(state: &mut State, ticket: u64, extension: Uuid) {
        state.waiting.retain(|(waiting, _)| *waiting != ticket);
        if !state
            .waiting
            .iter()
            .any(|(_, waiting)| *waiting == extension)
        {
            state.rotation.retain(|candidate| *candidate != extension);
        }
    }

    /// A place for a call of `extension` that must be over by `deadline`. `cancel` ends the wait.
    pub fn acquire(
        &self,
        extension: Uuid,
        deadline: Instant,
        cancel: &AtomicBool,
    ) -> Result<Slot<'_>, InvocationError> {
        let mut state = self.state();
        if cancel.load(Ordering::Acquire) {
            return Err(InvocationError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(InvocationError::Busy);
        }
        if state.waiting.is_empty() && self.has_room(&state, extension) {
            self.start(&mut state, extension);
            return Ok(Slot {
                scheduler: self,
                extension,
            });
        }
        let waiting_for_it = state
            .waiting
            .iter()
            .filter(|(_, waiting)| *waiting == extension)
            .count();
        if state.waiting.len() >= self.bounds.waiting_device
            || waiting_for_it >= self.bounds.waiting_per_extension
        {
            return Err(InvocationError::Busy);
        }
        let ticket = state.next_ticket;
        state.next_ticket += 1;
        state.waiting.push_back((ticket, extension));
        if !state.rotation.contains(&extension) {
            state.rotation.push(extension);
        }
        loop {
            if cancel.load(Ordering::Acquire) {
                Self::leave_queue(&mut state, ticket, extension);
                drop(state);
                self.changed.notify_all();
                return Err(InvocationError::Cancelled);
            }
            let now = Instant::now();
            if now >= deadline {
                Self::leave_queue(&mut state, ticket, extension);
                drop(state);
                self.changed.notify_all();
                return Err(InvocationError::Busy);
            }
            if self.next_ticket(&state) == Some(ticket) {
                Self::leave_queue(&mut state, ticket, extension);
                // The extension was served: it goes behind the others that wait.
                if state.rotation.contains(&extension) {
                    state.rotation.retain(|candidate| *candidate != extension);
                    state.rotation.push(extension);
                }
                self.start(&mut state, extension);
                drop(state);
                // Another waiter may fit as well.
                self.changed.notify_all();
                return Ok(Slot {
                    scheduler: self,
                    extension,
                });
            }
            let wait = (deadline - now).min(POLL);
            state = self
                .changed
                .wait_timeout(state, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

#[cfg(test)]
#[path = "scheduler_tests.rs"]
mod tests;
