//! Async work from a bridge method: the methods run on a blocking thread of the app's runtime
//! (`commands::frames`), and some of what they call is async (HTTP, the password service).

use std::cell::RefCell;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Runs `future` to its end on the app's runtime, or, in tests without one, on a runtime of its own.
pub fn block_on<F: Future>(future: F) -> F::Output {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => handle.block_on(future),
        Err(_) => tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime for one bridge call")
            .block_on(future),
    }
}

// Waits for the user inside a backend's host call (spec 110, FR-028, research R13).
//
// The host runner (`backend/host_runner.rs`) runs a backend's host call on a worker thread and
// gives that thread a `WaitScope`. A method that waits for a person (a dialog, a picker) wraps the
// wait in `user_wait`: the runner then does not count that time against the invocation's clock.
// Outside a backend there is no scope and `user_wait` only runs its work.

/// What the worker of one host call shares with the runner that waits for it.
pub struct WaitScope {
    cancel: Arc<AtomicBool>,
    /// When the wait that is running now began.
    waiting_since: Mutex<Option<Instant>>,
    /// The time of the waits that ended since the runner last took it, in nanoseconds.
    recorded_nanos: AtomicU64,
}

thread_local! {
    static SCOPE: RefCell<Option<Arc<WaitScope>>> = const { RefCell::new(None) };
}

impl WaitScope {
    pub fn new(cancel: Arc<AtomicBool>) -> Arc<Self> {
        Arc::new(Self {
            cancel,
            waiting_since: Mutex::new(None),
            recorded_nanos: AtomicU64::new(0),
        })
    }

    /// Makes this the scope of the current thread until the guard drops.
    pub fn enter(self: &Arc<Self>) -> ScopeGuard {
        let previous = SCOPE.with(|scope| scope.replace(Some(Arc::clone(self))));
        ScopeGuard { previous }
    }

    /// The invocation was cancelled: an update, a disable, a removal, the frame's close or the
    /// vault's close.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    /// When the wait that is running now began, if one is.
    pub fn waiting_since(&self) -> Option<Instant> {
        *self
            .waiting_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The time of the waits that ended since the last call; it is returned once.
    pub fn take_recorded(&self) -> Duration {
        Duration::from_nanos(self.recorded_nanos.swap(0, Ordering::AcqRel))
    }
}

pub struct ScopeGuard {
    previous: Option<Arc<WaitScope>>,
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        SCOPE.with(|scope| *scope.borrow_mut() = self.previous.take());
    }
}

/// Whether the call that runs on this thread was cancelled. False outside a backend's host call.
pub fn cancel_requested() -> bool {
    SCOPE.with(|scope| scope.borrow().as_ref().is_some_and(|s| s.cancelled()))
}

/// Runs `work`, which waits for the user. Inside a backend's host call the time it takes is
/// recorded for the runner, even when `work` panics; elsewhere it is plain `work()`.
pub fn user_wait<R>(work: impl FnOnce() -> R) -> R {
    let Some(scope) = SCOPE.with(|scope| scope.borrow().clone()) else {
        return work();
    };
    let began = Instant::now();
    *scope
        .waiting_since
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(began);
    struct End(Arc<WaitScope>, Instant);
    impl Drop for End {
        fn drop(&mut self) {
            // The time is recorded before the wait is marked over, so the runner never sees a
            // moment with neither.
            let nanos = u64::try_from(self.1.elapsed().as_nanos()).unwrap_or(u64::MAX);
            self.0.recorded_nanos.fetch_add(nanos, Ordering::AcqRel);
            *self
                .0
                .waiting_since
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
        }
    }
    let _end = End(scope, began);
    work()
}

/// How often a wait for an answer looks at the cancel flag.
const ANSWER_STEP: Duration = Duration::from_millis(20);

/// The answer a person gives to a question of haex-vault (a dialog, a chooser), waited for at most
/// `limit`. `None` when none came: the limit passed, the sender is gone (the frame ended), or, in a
/// backend's host call, the invocation was cancelled (an update, a disable, the frame's or the
/// vault's close). The wait counts as a wait for the user (`user_wait`).
pub fn recv_answer<T>(waiting: &Receiver<T>, limit: Duration) -> Option<T> {
    user_wait(|| {
        let end = Instant::now() + limit;
        loop {
            if cancel_requested() {
                return None;
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            match waiting.recv_timeout(left.min(ANSWER_STEP)) {
                Ok(answer) => return Some(answer),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    })
}

#[cfg(test)]
#[path = "blocking_tests.rs"]
mod tests;
