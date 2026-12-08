//! The one throttle of `haex:message-history-appended` (spec 117 research R7, contracts/events.md).
//!
//! Three writers announce new entries: the toast command, the diagnostic sink after an append and
//! the extension log. The open page then reads what is new. A flood of lines must cost one event a
//! second: the first append after a quiet second sends at once, later ones within the second send
//! one event at its end. The sink calls this on its writer thread, so nothing here logs.

use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter as _, Runtime};

/// The event the open "Meldungen" page listens to; it carries no payload.
pub const EVENT_APPENDED: &str = "haex:message-history-appended";
const WINDOW: Duration = Duration::from_secs(1);

type Emit = Box<dyn Fn() + Send + Sync>;

static EMIT: OnceLock<Emit> = OnceLock::new();
static GATE: LazyLock<Gate> = LazyLock::new(|| {
    Gate::new(WINDOW, || {
        if let Some(emit) = EMIT.get() {
            emit();
        }
    })
});

/// Lets the gate reach the window; called once in the app setup. A later call changes nothing.
pub fn install<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let _ = EMIT.set(Box::new(move || {
        let _ = app.emit(EVENT_APPENDED, ());
    }));
}

/// Says that an entry was added to one of the sources of the history. Without [`install`] it
/// does nothing.
pub fn appended() {
    #[cfg(test)]
    APPENDED_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    GATE.appended();
}

/// How often [`appended`] was called in this test process, so the callers' tests can see it.
#[cfg(test)]
pub(crate) static APPENDED_CALLS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[derive(Default)]
struct State {
    last_sent: Option<Instant>,
    pending: bool,
    timer: bool,
}

struct Shared {
    window: Duration,
    emit: Emit,
    state: Mutex<State>,
}

/// A throttle that sends at most one event per window.
pub(crate) struct Gate(Arc<Shared>);

impl Gate {
    pub(crate) fn new(window: Duration, emit: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(Shared {
            window,
            emit: Box::new(emit),
            state: Mutex::new(State::default()),
        }))
    }

    pub(crate) fn appended(&self) {
        let now = Instant::now();
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.timer {
            state.pending = true;
            return;
        }
        match state.last_sent {
            Some(last) if now.duration_since(last) < self.0.window => {
                state.pending = true;
                state.timer = true;
                drop(state);
                self.wake_at(last + self.0.window);
            }
            _ => {
                state.last_sent = Some(now);
                drop(state);
                (self.0.emit)();
            }
        }
    }

    /// Sends the pending event at `deadline`, the end of the window.
    fn wake_at(&self, deadline: Instant) {
        let shared = Arc::clone(&self.0);
        let spawned = thread::Builder::new()
            .name("message-history-notify".into())
            .spawn(move || {
                thread::sleep(deadline.saturating_duration_since(Instant::now()));
                let mut state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
                state.timer = false;
                if !std::mem::take(&mut state.pending) {
                    return;
                }
                state.last_sent = Some(Instant::now());
                drop(state);
                (shared.emit)();
            });
        if spawned.is_err() {
            // No thread: send now rather than lose the event; the next append arms the timer again.
            let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.timer = false;
            state.pending = false;
            state.last_sent = Some(Instant::now());
            drop(state);
            (self.0.emit)();
        }
    }
}

#[cfg(test)]
#[path = "notify_tests.rs"]
mod tests;
