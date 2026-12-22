//! A backend panic reaches the diagnostic log and the window (issue #1336, RULE-8 stage 2).
//!
//! The hook hands the location and the message of a panic to its own reporter thread, which
//! writes an ERROR line into the diagnostic log (so "Meldungen" shows it) and tells the window,
//! which shows one error toast. The panicking thread waits for the reporter at most [`WAIT`]: a
//! lock it still holds cannot block it for longer, and a panic of the reporter itself (the
//! logger broke) is not reported again, so the hook never recurses. The earlier hook runs after
//! it, so the panic still reaches stderr as before.

use std::panic::{self, PanicHookInfo};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Emitter as _, Runtime};

/// The window shows the error toast; no payload, the details are in the log.
pub const EVENT_PANIC: &str = "haex:backend-panic";
/// The origin of the line in the diagnostic log.
const ORIGIN: &str = "panic";
const REPORTER: &str = "panic-reporter";
const WAIT: Duration = Duration::from_secs(1);

type Request = (String, SyncSender<()>);

/// Reports every later panic to the diagnostic log and the window; called first in the app setup.
pub fn install<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    install_with(
        |line| log::error!(target: ORIGIN, "{line}"),
        move || {
            let _ = app.emit(EVENT_PANIC, ());
        },
    );
}

/// [`install`] with the log and the window replaced: the seam of the tests.
pub(crate) fn install_with(
    log: impl Fn(&str) + Send + 'static,
    announce: impl Fn() + Send + 'static,
) {
    let (sender, receiver) = mpsc::channel::<Request>();
    let reporter = thread::Builder::new()
        .name(REPORTER.into())
        .spawn(move || {
            for (line, done) in receiver {
                log(&line);
                announce();
                let _ = done.send(());
            }
        });
    if reporter.is_err() {
        return;
    }
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        if thread::current().name() != Some(REPORTER) {
            report(&sender, info);
        }
        previous(info);
    }));
}

fn report(sender: &Sender<Request>, info: &PanicHookInfo<'_>) {
    let (done, finished) = mpsc::sync_channel(1);
    if sender.send((line(info), done)).is_ok() {
        let _ = finished.recv_timeout(WAIT);
    }
}

fn line(info: &PanicHookInfo<'_>) -> String {
    let location = info
        .location()
        .map_or_else(|| "an unknown location".to_owned(), ToString::to_string);
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("(no text)");
    format!("panic at {location}: {message}")
}

#[cfg(test)]
#[path = "panic_report_tests.rs"]
mod panic_report_tests;
