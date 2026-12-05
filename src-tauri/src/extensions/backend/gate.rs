//! The gate of an extension's backend calls (spec 110, FR-019, FR-020, research R8): an update,
//! a disable or a removal ends the calls that run, lets none start meanwhile, applies its change
//! and then lets the next calls in against the new state.
//!
//! A call `enter`s before it reads the component and holds the [`Entered`] until it is over.
//! `cancel_and_drain` sets the extension's cancel flag (a running call sees it within one epoch
//! tick and a waiting call leaves the queue), keeps new calls out, waits until every entered call
//! has left, runs the change, clears the flag and lets the waiting calls in.
//!
//! The gate lives in the host and not in the runtime, so an extension without a backend never
//! starts an engine, even when it is updated or removed.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use uuid::Uuid;

#[derive(Default)]
struct State {
    /// Calls that entered and have not left.
    entered: usize,
    /// A change is being applied: nobody enters.
    applying: bool,
}

#[derive(Default)]
struct ExtensionGate {
    state: Mutex<State>,
    changed: Condvar,
    cancel: Arc<AtomicBool>,
}

impl ExtensionGate {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
pub struct Gate {
    gates: Mutex<HashMap<Uuid, Arc<ExtensionGate>>>,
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

    /// Wait while a change is applied, then count this call in.
    pub fn enter(&self, extension: Uuid) -> Entered {
        let gate = self.of(extension);
        {
            let mut state = gate.state();
            while state.applying {
                state = gate
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            state.entered += 1;
        }
        Entered { gate }
    }

    /// End the running calls of `extension`, apply `change` with none running and none starting,
    /// and let the calls that wait in. Returns what `change` returns.
    pub fn cancel_and_drain<R>(&self, extension: Uuid, change: impl FnOnce() -> R) -> R {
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
        gate.cancel.store(true, Ordering::Release);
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
        self.0.cancel.store(false, Ordering::Release);
        self.0.state().applying = false;
        self.0.changed.notify_all();
    }
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
