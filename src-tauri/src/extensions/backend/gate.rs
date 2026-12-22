//! The gate of an extension's backend calls (spec 110, FR-019, FR-020, research R8): an update,
//! a disable or a removal ends the calls that run, lets none start meanwhile, applies its change,
//! and cancels calls that waited with a frame context from before the transition.
//!
//! A call `enter`s before it reads the component and holds the [`Entered`] until it is over.
//! `cancel_and_drain` sets the extension's cancel flag (a running call sees it within one epoch
//! tick and a waiting call leaves the queue), keeps new calls out, waits until every entered call
//! has left, runs the change and clears the flag. Calls that waited through the change are cancelled.
//!
//! The gate lives in the host and not in the runtime, so an extension without a backend never
//! starts an engine, even when it is updated or removed.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Instant;

use super::error::InvocationError;
use uuid::Uuid;

/// How a change meets the calls that run (spec 110 FR-033, research R16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeMode {
    /// Cancel the running calls and apply the change when they have left.
    End,
    /// Keep new calls out and let the running ones finish with their own results; the change is
    /// applied after them. [`Gate::escalate`] turns it into [`ChangeMode::End`].
    Wait,
}

#[derive(Default)]
struct State {
    /// Calls that entered and have not left.
    entered: usize,
    /// A change is being applied: nobody enters.
    applying: bool,
    /// The UI operation that owns an escalation, when this change was started from a question.
    operation_id: Option<Uuid>,
    /// Calls waiting for a change to finish.
    waiting: usize,
    /// Changes whenever a backend transition starts or finishes.
    generation: u64,
}

#[derive(Default)]
struct ExtensionGate {
    state: Mutex<State>,
    changed: Condvar,
    cancel: Arc<AtomicBool>,
    /// The vault session is ending: the cancel flag stays set (see [`Gate::cancel_all`]).
    closed: AtomicBool,
}

impl ExtensionGate {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
pub struct Gate {
    gates: Mutex<HashMap<Uuid, Arc<ExtensionGate>>>,
    /// Device-wide bound for calls waiting at an extension transition.
    waiting_device: Mutex<usize>,
    /// The vault session is ending: nothing enters any more.
    closed: AtomicBool,
}

/// A call inside the gate. Dropping it lets a waiting change go on.
pub struct Entered {
    gate: Arc<ExtensionGate>,
}

impl Entered {
    /// Set while the extension is being updated, disabled or removed.
    pub fn cancel(&self) -> &Arc<AtomicBool> {
        &self.gate.cancel
    }
}

impl Drop for Entered {
    fn drop(&mut self) {
        self.gate.state().entered -= 1;
        self.gate.changed.notify_all();
    }
}

impl Gate {
    fn of(&self, extension: Uuid) -> Arc<ExtensionGate> {
        self.gates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(extension)
            .or_default()
            .clone()
    }

    /// Wait while a change is applied, then count this call in. Calls that waited through a
    /// transition are cancelled because their frame may still name the previous bundle.
    pub fn enter(
        &self,
        extension: Uuid,
        deadline: Instant,
        max_waiters: usize,
        max_device_waiters: usize,
    ) -> Result<Entered, InvocationError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(InvocationError::Cancelled);
        }
        let gate = self.of(extension);
        {
            let mut state = gate.state();
            if Instant::now() >= deadline {
                return Err(InvocationError::Busy);
            }
            if state.applying {
                if state.waiting >= max_waiters {
                    return Err(InvocationError::Busy);
                }
                let mut waiting_device = self
                    .waiting_device
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if *waiting_device >= max_device_waiters {
                    return Err(InvocationError::Busy);
                }
                let generation = state.generation;
                state.waiting += 1;
                *waiting_device += 1;
                drop(waiting_device);
                loop {
                    if state.generation != generation || self.closed.load(Ordering::Acquire) {
                        state.waiting -= 1;
                        *self
                            .waiting_device
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) -= 1;
                        gate.changed.notify_all();
                        return Err(InvocationError::Cancelled);
                    }
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        state.waiting -= 1;
                        *self
                            .waiting_device
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) -= 1;
                        gate.changed.notify_all();
                        return Err(InvocationError::Busy);
                    }
                    state = gate
                        .changed
                        .wait_timeout(state, remaining)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
            }
            state.entered += 1;
        }
        Ok(Entered { gate })
    }

    /// The extensions that ever ran, or tried to run, a backend call in this process.
    pub fn extensions(&self) -> Vec<Uuid> {
        self.gates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .copied()
            .collect()
    }

    /// The vault session ends (spec 110, FR-027): every call that runs or waits is cancelled and
    /// none enters again. Never undone: the process ends with the session, and a late call must
    /// not start in the window between the close and the end.
    pub fn cancel_all(&self) {
        self.closed.store(true, Ordering::Release);
        let gates: Vec<_> = self
            .gates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect();
        for gate in gates {
            // Both flags under the lock: a change ending now clears the cancel flag only while
            // the gate is not closed, and checks that under this lock too. Taking the lock also
            // lets a waiter that is between its check and its wait see the flags.
            let state = gate.state();
            gate.closed.store(true, Ordering::Release);
            gate.cancel.store(true, Ordering::Release);
            drop(state);
            gate.changed.notify_all();
        }
    }

    /// How many calls of `extension` run now.
    pub fn running(&self, extension: Uuid) -> usize {
        self.of(extension).state().entered
    }

    /// Whether a change of `extension` is being applied now (waiting for calls or running).
    pub fn is_applying(&self, extension: Uuid) -> bool {
        self.of(extension).state().applying
    }

    /// A waiting change of `extension` stops waiting: its running calls are cancelled. Does
    /// nothing when no change is being applied, so a stray call cannot cancel the next call.
    pub fn escalate(&self, extension: Uuid) {
        self.escalate_for(extension, None);
    }

    /// Escalates only the change that owns `operation_id`.
    pub fn escalate_for(&self, extension: Uuid, operation_id: Option<Uuid>) {
        let gate = self.of(extension);
        let state = gate.state();
        if state.applying && state.operation_id == operation_id {
            gate.cancel.store(true, Ordering::Release);
        }
        drop(state);
        gate.changed.notify_all();
    }

    /// End the running calls of `extension` and apply `change` with none running and none starting.
    /// Calls waiting to enter during the change are cancelled. Returns what `change` returns.
    pub fn cancel_and_drain<R>(&self, extension: Uuid, change: impl FnOnce() -> R) -> R {
        self.change(extension, ChangeMode::End, change)
    }

    /// Apply `change` to `extension` with none of its calls running and none starting: `End`
    /// cancels the running calls first, `Wait` lets them finish. Calls waiting to enter during the
    /// change are cancelled. Returns what `change` returns.
    pub fn change<R>(&self, extension: Uuid, mode: ChangeMode, change: impl FnOnce() -> R) -> R {
        self.change_for(extension, mode, None, change)
    }

    /// Applies a change with an optional owner for user initiated escalation.
    pub fn change_for<R>(
        &self,
        extension: Uuid,
        mode: ChangeMode,
        operation_id: Option<Uuid>,
        change: impl FnOnce() -> R,
    ) -> R {
        let gate = self.of(extension);
        let mut state = gate.state();
        // Another change on the same extension goes first.
        while state.applying {
            state = gate
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state.applying = true;
        state.operation_id = operation_id;
        state.generation = state.generation.wrapping_add(1);
        if mode == ChangeMode::End {
            gate.cancel.store(true, Ordering::Release);
        }
        gate.changed.notify_all();
        while state.entered > 0 {
            state = gate
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        drop(state);
        // A panic in `change` must not leave the extension closed for good.
        let restore = Restore(&gate);
        let result = change();
        drop(restore);
        result
    }
}

/// Opens the gate again when a change ends, also by a panic.
struct Restore<'a>(&'a Arc<ExtensionGate>);

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        // The flag clears under the lock, like `escalate` sets it, so a late escalation either
        // lands before the clear or sees that no change applies. After the vault's close it
        // stays set.
        let mut state = self.0.state();
        if !self.0.closed.load(Ordering::Acquire) {
            self.0.cancel.store(false, Ordering::Release);
        }
        state.generation = state.generation.wrapping_add(1);
        state.applying = false;
        state.operation_id = None;
        drop(state);
        self.0.changed.notify_all();
    }
}

#[cfg(test)]
#[path = "gate_test_support.rs"]
mod test_support;

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
