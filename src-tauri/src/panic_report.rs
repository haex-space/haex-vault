//! A backend panic may reach the attached vault log and the window (issue #1336, RULE-8 stage 2).
//!
//! The hook captures the current log session without blocking and sends only the panic location
//! (never its payload) to its reporter thread. That thread acknowledges whether the matching
//! session's writer stored the location before it tells the window which toast to show. A panic
//! before unlock sends no log text. The panicking thread waits at most [`WAIT`]: a lock it still
//! holds cannot block it for longer, and a panic of the reporter itself is not reported again, so
//! the hook never recurses. The earlier hook runs after it, so the panic still reaches stderr.

use std::panic::{self, AssertUnwindSafe, PanicHookInfo};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Emitter as _, Runtime};

/// The window shows the error toast; payload is `true` only if its location was stored.
pub const EVENT_PANIC: &str = "haex:backend-panic";
const REPORTER: &str = "panic-reporter";
const WAIT: Duration = Duration::from_secs(1);

type Request = (Option<(String, String)>, SyncSender<()>);
pub(crate) type Hook = Box<dyn Fn(&PanicHookInfo<'_>) + Send + Sync + 'static>;

/// Reports every later panic to the diagnostic log and the window; called first in the app setup.
pub fn install<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let _ = install_with(
        crate::diagnostic_log::session_id,
        crate::diagnostic_log::write_panic,
        move |recorded| {
            let _ = app.emit(EVENT_PANIC, recorded);
        },
    );
}

/// [`install`] with the log and the window replaced: the seam of the tests.
pub(crate) fn install_with(
    session: impl Fn() -> Option<String> + Send + Sync + 'static,
    log: impl Fn(&str, &str) -> bool + Send + 'static,
    announce: impl Fn(bool) + Send + 'static,
) -> Option<Hook> {
    let (sender, receiver) = mpsc::channel::<Request>();
    let reporter = thread::Builder::new().name(REPORTER.into()).spawn(move || {
        for (entry, done) in receiver {
            let recorded = entry.is_some_and(|(session, line)| {
                panic::catch_unwind(AssertUnwindSafe(|| log(&session, &line))).unwrap_or(false)
            });
            let _ = panic::catch_unwind(AssertUnwindSafe(|| announce(recorded)));
            let _ = done.send(());
        }
    });
    if reporter.is_err() {
        return None;
    }
    let previous: std::sync::Arc<dyn Fn(&PanicHookInfo<'_>) + Send + Sync> =
        panic::take_hook().into();
    let installed_previous = std::sync::Arc::clone(&previous);
    let current_session = std::sync::Arc::new(session);
    panic::set_hook(Box::new(move |info| {
        if thread::current().name() != Some(REPORTER) {
            report(&sender, info, current_session());
        }
        installed_previous(info);
    }));
    Some(Box::new(move |info| previous(info)))
}

fn report(sender: &Sender<Request>, info: &PanicHookInfo<'_>, session: Option<String>) {
    let (done, finished) = mpsc::sync_channel(1);
    let entry = session.map(|session| (session, line(info)));
    if sender.send((entry, done)).is_ok() {
        let _ = finished.recv_timeout(WAIT);
    }
}

fn line(info: &PanicHookInfo<'_>) -> String {
    let location = info
        .location()
        .map_or_else(|| "an unknown location".to_owned(), ToString::to_string);
    format!("panic at {location}")
}

#[cfg(test)]
#[path = "panic_report_tests.rs"]
mod panic_report_tests;
