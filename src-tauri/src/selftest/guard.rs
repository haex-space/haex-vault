//! One run at a time (spec 111 FR-019): a second start finds the guard taken and is refused with
//! the reason. The guard also tells the owner of the kind `self-test` that a deletion has to wait.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::error::HaexError;

/// The run in progress, if any.
pub struct RunGuard {
    active: Mutex<Option<Holder>>,
    /// The person asked the run to stop; the run looks at it between checks.
    stop: AtomicBool,
}

/// What holds the guard.
#[derive(Clone)]
struct Holder {
    /// The id of the run, or the name of the work.
    id: String,
    is_run: bool,
}

/// Holds the guard of one run until it is dropped.
pub struct Running<'a> {
    guard: &'a RunGuard,
}

/// The guard of this process.
pub static RUN: RunGuard = RunGuard::new();

impl RunGuard {
    pub const fn new() -> Self {
        Self {
            active: Mutex::new(None),
            stop: AtomicBool::new(false),
        }
    }

    /// Takes the guard for `run_id`; refused while another run holds it.
    pub fn begin(&self, run_id: &str) -> Result<Running<'_>, HaexError> {
        self.take(run_id, true)
    }

    /// Takes the guard for work that must not overlap a run (saving a report, deleting, cleaning
    /// up); it is not shown as a run.
    pub fn begin_work(&self, name: &str) -> Result<Running<'_>, HaexError> {
        self.take(name, false)
    }

    fn take(&self, id: &str, is_run: bool) -> Result<Running<'_>, HaexError> {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Holder { id: other, .. }) = active.as_ref() {
            return Err(HaexError::InvalidInput {
                reason: format!("a self-test run is already active ({other})"),
            });
        }
        *active = Some(Holder {
            id: id.to_owned(),
            is_run,
        });
        self.stop.store(false, Ordering::SeqCst);
        Ok(Running { guard: self })
    }

    /// Asks the run in progress to stop at its next check; `false` when none is running.
    pub fn request_stop(&self) -> bool {
        let active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if active.is_some() {
            self.stop.store(true, Ordering::SeqCst);
        }
        active.is_some()
    }

    /// What holds the guard: the id of the run or the name of the work.
    pub fn active(&self) -> Option<String> {
        self.holder().map(|holder| holder.id)
    }

    /// The id of the run in progress; other work that holds the guard is none.
    pub fn active_run(&self) -> Option<String> {
        self.holder()
            .filter(|holder| holder.is_run)
            .map(|holder| holder.id)
    }

    fn holder(&self) -> Option<Holder> {
        self.active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Running<'_> {
    /// Whether the person asked the run to stop.
    pub fn stop_requested(&self) -> bool {
        self.guard.stop.load(Ordering::SeqCst)
    }
}

impl Default for RunGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        *self
            .guard
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}
