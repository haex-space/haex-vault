//! Backpressure for `shell:output` (spec 017, US11): the SDK of each frame acknowledges the
//! output events it handed on (`extension_shell_ack {sessionId, count}`), and a shell's output is
//! read on only while every acknowledging frame has fewer than [`WINDOW`] of them open. Holding
//! the reading back holds the shell too: it blocks on its terminal, as on a slow one.
//!
//! A frame that never acknowledged (an SDK from before the ack, a frame still loading) is not
//! waited for, and neither is a closed one. Events or acknowledgements can be lost (the frame's
//! page loaded anew, an `ack` call failed), so a frame never holds the reading back for good: one
//! that has a full window and acknowledges nothing for [`STALL`] is no longer waited for. With its
//! next acknowledgement it counts again, from zero; so does a frame whose page loaded anew
//! ([`Flow::forget`]). Ending the session stops all waiting.
//!
//! An event is counted before it goes out, so its acknowledgement never comes first; a count
//! beyond what was sent (events of the time before the counting started afresh) is cut off.
//!
//! A WebSocket connection (spec 123) uses the same flow with two differences. Its window also
//! counts bytes ([`Flow::with_window`], [`Flow::sent_sized`]), and it is [strict](Flow::strict):
//! a frame is waited for from its first message on and for as long as it takes, because the
//! relaxations above would let messages past the window and so break the bound on what a
//! flooding server can make the app hold. Its reader waits with
//! [`Flow::wait_for_room_async`]; the shell's blocking reader keeps [`Flow::wait_for_room`].

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

/// Output events a frame may have open before the reading waits; at most 8 KiB each.
pub const WINDOW: u64 = 32;
/// How long a frame with a full window may acknowledge nothing before it is no longer waited for.
pub const STALL: Duration = Duration::from_secs(2);
/// How often a waiting reader looks again whether a frame it waits for has closed or stalled.
const RECHECK: Duration = Duration::from_millis(250);

/// The output events of one session per frame: sent, and acknowledged by frames that do.
pub(crate) struct Flow {
    state: Mutex<State>,
    changed: Condvar,
    /// The async counterpart of `changed`, for readers that are tasks.
    wake: Notify,
    stall: Duration,
    /// Unacknowledged events a frame may have open.
    window: u64,
    /// Unacknowledged bytes a frame may have open; none for a flow that counts no bytes.
    byte_window: Option<u64>,
    /// No stall rule and no "never acknowledged is not waited for": the window is never bypassed.
    strict: bool,
    /// How many acknowledgements arrived, whatever they counted.
    acknowledgements: AtomicU64,
}

impl Default for Flow {
    fn default() -> Self {
        Self::with_stall(STALL)
    }
}

#[derive(Default)]
struct State {
    frames: HashMap<String, Counter>,
    ended: bool,
}

/// One frame's events of one session.
#[derive(Default)]
struct Counter {
    sent: u64,
    acknowledged: u64,
    /// The frame acknowledges: the reading waits for it.
    acking: bool,
    /// Since when the frame's window has been full without an acknowledgement.
    full_since: Option<Instant>,
    /// The sizes of the sized events that are not acknowledged yet, oldest first.
    sizes: VecDeque<u64>,
    /// The sum of `sizes`.
    open_bytes: u64,
}

impl Counter {
    fn open(&self) -> u64 {
        self.sent.saturating_sub(self.acknowledged)
    }
}

impl Flow {
    pub(crate) fn with_stall(stall: Duration) -> Self {
        Self {
            state: Mutex::default(),
            changed: Condvar::new(),
            wake: Notify::new(),
            stall,
            window: WINDOW,
            byte_window: None,
            strict: false,
            acknowledgements: AtomicU64::new(0),
        }
    }

    /// A flow whose window is `messages` events and `bytes` bytes, whichever is reached first.
    pub(crate) fn with_window(messages: u64, bytes: u64) -> Self {
        Self {
            window: messages,
            byte_window: Some(bytes),
            ..Self::default()
        }
    }

    /// Makes the flow strict: every frame is waited for from its first event, for as long as it
    /// takes, and the window is never bypassed.
    pub(crate) fn strict(self) -> Self {
        Self {
            strict: true,
            ..self
        }
    }

    fn wake_all(&self) {
        self.changed.notify_all();
        self.wake.notify_waiters();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One output event goes to `frame`; called before it goes out.
    pub(crate) fn sent(&self, frame: &str) {
        self.count(frame, None);
    }

    /// One event of `bytes` bytes goes to `frame`; called before it goes out. The bytes count
    /// until the event is acknowledged.
    pub(crate) fn sent_sized(&self, frame: &str, bytes: u64) {
        self.count(frame, Some(bytes));
    }

    fn count(&self, frame: &str, bytes: Option<u64>) {
        let mut state = self.lock();
        let counter = state.frames.entry(frame.to_owned()).or_default();
        counter.sent += 1;
        counter.acking |= self.strict;
        if let Some(bytes) = bytes {
            counter.sizes.push_back(bytes);
            counter.open_bytes = counter.open_bytes.saturating_add(bytes);
        }
    }

    /// `frame` handed on `count` more events; never more than it was sent. A frame that was not
    /// waited for (never acknowledged, stalled, loaded anew) starts counting afresh: the events
    /// this count is about went out before.
    pub(crate) fn acknowledge(&self, frame: &str, count: u64) {
        self.acknowledgements.fetch_add(1, Ordering::SeqCst);
        let mut state = self.lock();
        let counter = state.frames.entry(frame.to_owned()).or_default();
        if counter.acking {
            let counted = count.min(counter.open());
            counter.acknowledged += counted;
            for _ in 0..counted {
                let size = counter.sizes.pop_front().unwrap_or(0);
                counter.open_bytes = counter.open_bytes.saturating_sub(size);
            }
        } else {
            *counter = Counter {
                acking: true,
                ..Counter::default()
            };
        }
        counter.full_since = None;
        drop(state);
        self.wake_all();
    }

    /// How many acknowledgements arrived so far: a reader that waited for room tells from two
    /// readings whether any came meanwhile.
    pub(crate) fn acknowledgements(&self) -> u64 {
        self.acknowledgements.load(Ordering::SeqCst)
    }

    /// `frame` loaded a new page: what its old page had open is lost. It is not waited for until
    /// it acknowledges again.
    pub(crate) fn forget(&self, frame: &str) {
        self.lock().frames.remove(frame);
        self.wake_all();
    }

    /// The session ended: nobody waits any more.
    pub(crate) fn end(&self) {
        self.lock().ended = true;
        self.wake_all();
    }

    /// Whether the reading may go on: no acknowledging frame among `frames` has a full window
    /// for an event of `bytes` bytes. Frames no longer in `frames` are forgotten; a frame whose
    /// window stays full for the stall time is no longer waited for (never in a strict flow).
    fn has_room(&self, frames: &[String], bytes: u64) -> bool {
        let mut state = self.lock();
        if state.ended {
            return true;
        }
        state.frames.retain(|frame, _| frames.contains(frame));
        let now = Instant::now();
        let mut full = false;
        for counter in state.frames.values_mut() {
            if !counter.acking || !self.is_full(counter, bytes) {
                counter.full_since = None;
                continue;
            }
            if self.strict {
                full = true;
                continue;
            }
            let since = *counter.full_since.get_or_insert(now);
            if now.duration_since(since) >= self.stall {
                counter.acking = false;
                counter.full_since = None;
            } else {
                full = true;
            }
        }
        !full
    }

    /// Whether `counter` has no room for one more event of `bytes` bytes. With no bytes (0) the
    /// byte window is full once it is reached; an event always fits an empty window.
    fn is_full(&self, counter: &Counter, bytes: u64) -> bool {
        let open_bytes = counter.open_bytes;
        counter.open() >= self.window
            || self.byte_window.is_some_and(|window| {
                open_bytes >= window
                    || (open_bytes > 0 && open_bytes.saturating_add(bytes) > window)
            })
    }

    /// How long a waiting reader sleeps before it looks again.
    fn recheck(&self) -> Duration {
        RECHECK.min(self.stall)
    }

    /// Waits until every acknowledging frame among `open` has room for another event. Frames no
    /// longer in `open` are forgotten; a frame whose window stays full for the stall time is no
    /// longer waited for.
    pub(crate) fn wait_for_room(&self, open: impl Fn() -> Vec<String>) {
        loop {
            if self.has_room(&open(), 0) {
                return;
            }
            let state = self.lock();
            let _ = self.changed.wait_timeout(state, self.recheck());
        }
    }

    /// [`Flow::wait_for_room`] for a task, for an event of `bytes` bytes (0 before the event is
    /// read and its size is not known yet).
    pub(crate) async fn wait_for_room_async(&self, open: impl Fn() -> Vec<String>, bytes: u64) {
        loop {
            let woken = self.wake.notified();
            tokio::pin!(woken);
            woken.as_mut().enable();
            if self.has_room(&open(), bytes) {
                return;
            }
            let _ = tokio::time::timeout(self.recheck(), woken).await;
        }
    }
}

#[cfg(test)]
#[path = "flow_test_support.rs"]
mod test_support;

#[cfg(test)]
#[path = "flow_tests.rs"]
mod flow_tests;
