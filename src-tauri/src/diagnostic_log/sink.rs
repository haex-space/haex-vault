//! The one place log records are written to a vault's folder (spec 098; research R1).
//!
//! The sink is a `log::Log` behind a swappable writer. With no writer attached it drops every
//! record: nothing is written, kept or buffered before a vault is unlocked (FR-008). With one it
//! formats the line, checks the level and writes it, and it never touches a file outside the
//! folder it was attached to (FR-007). A failing disk never fails the app: the line is dropped,
//! the sink remembers it (FR-016) and tries again on the next record.

use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};
use std::thread::{self};
use std::time::Duration;

use jiff::civil::DateTime;
use log::{Level, Log, Metadata, Record};
use uuid::Uuid;

use super::level::LogLevel;

mod writer;

use writer::{writer_loop, Writer, WriterCommand};

/// The origin of a record the interface wrote.
pub const UI_ORIGIN: &str = "ui";
/// The longest record, in bytes; a longer text is cut (an error text that carries a page).
pub const MAX_RECORD: usize = 16 * 1024;
const CUT: &str = " …[cut]";

const STANDARD: u8 = 0;
const VERBOSE: u8 = 1;
const DETACHED: u8 = 2;
const QUEUE_CAPACITY: usize = 512;
const PANIC_WRITE_WAIT: Duration = Duration::from_secs(1);

thread_local! {
    static IN_SINK_WRITE: Cell<bool> = const { Cell::new(false) };
}

struct SinkWriteGuard;

impl SinkWriteGuard {
    fn enter() -> Option<Self> {
        IN_SINK_WRITE.with(|inside| {
            if inside.replace(true) {
                None
            } else {
                Some(Self)
            }
        })
    }
}

impl Drop for SinkWriteGuard {
    fn drop(&mut self) {
        IN_SINK_WRITE.with(|inside| inside.set(false));
    }
}

struct Attached {
    level: LogLevel,
    session: String,
}

struct Shared {
    unwritable: AtomicBool,
    on_unwritable: OnceLock<Box<dyn Fn() + Send + Sync>>,
    on_writable: OnceLock<Box<dyn Fn() + Send + Sync>>,
    on_appended: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

pub struct DiagnosticSink {
    attached: Mutex<Option<Attached>>,
    /// The level as the cheap check of `enabled`, or `DETACHED`.
    level: AtomicU8,
    writer: Mutex<Option<Writer>>,
    shared: Arc<Shared>,
}

impl DiagnosticSink {
    pub fn new() -> Self {
        Self {
            attached: Mutex::new(None),
            level: AtomicU8::new(DETACHED),
            writer: Mutex::new(None),
            shared: Arc::new(Shared {
                unwritable: AtomicBool::new(false),
                on_unwritable: OnceLock::new(),
                on_writable: OnceLock::new(),
                on_appended: OnceLock::new(),
            }),
        }
    }

    /// Runs `hook` when a write fails after the earlier ones went through. It must not log.
    pub fn on_unwritable(&self, hook: impl Fn() + Send + Sync + 'static) {
        // The first hook stays: the app handle it holds is the same for every vault.
        let _ = self.shared.on_unwritable.set(Box::new(hook));
    }

    /// Runs when a successful append recovers from an earlier failed write. It must not log.
    pub fn on_writable(&self, hook: impl Fn() + Send + Sync + 'static) {
        let _ = self.shared.on_writable.set(Box::new(hook));
    }

    /// Runs after every record that reached the file (spec 117 research R7: the message history
    /// hears of new lines). It runs on the writer thread and must not log.
    pub fn on_appended(&self, hook: impl Fn() + Send + Sync + 'static) {
        let _ = self.shared.on_appended.set(Box::new(hook));
    }

    /// Starts writing into `folder`, at `level`, from now on; what an earlier folder held is not
    /// touched again. Returns the token of this attachment. A failure leaves the sink detached.
    pub fn attach(&self, folder: &Path, level: LogLevel) -> std::io::Result<String> {
        if let Err(error) = self.ensure_writer() {
            self.failed();
            return Err(error);
        }
        self.lock().take();
        self.level.store(DETACHED, Ordering::Release);
        let session = Uuid::new_v4().to_string();
        let (reply, result) = mpsc::sync_channel(1);
        if self
            .sender()?
            .send(WriterCommand::Attach {
                folder: folder.to_path_buf(),
                limits: level.limits(),
                session: session.clone(),
                reply,
            })
            .is_err()
        {
            self.failed();
            return Err(channel_error(mpsc::RecvError));
        }
        if let Err(error) = result.recv().map_err(channel_error)? {
            self.failed();
            return Err(error);
        }
        *self.lock() = Some(Attached {
            level,
            session: session.clone(),
        });
        self.level.store(code(level), Ordering::Release);
        self.shared.unwritable.store(false, Ordering::Release);
        Ok(session)
    }

    /// Flushes and stops writing; later records are dropped again.
    pub fn detach(&self) {
        self.level.store(DETACHED, Ordering::Release);
        self.lock().take();
        let Ok(sender) = self.sender() else {
            return;
        };
        let (reply, result) = mpsc::sync_channel(1);
        let Ok(()) = sender.send(WriterCommand::Detach(reply)) else {
            self.failed();
            return;
        };
        if result.recv().map_or(true, |result| result.is_err()) {
            self.failed();
        }
    }

    /// Empties the attached log through its own writer: the lines queued so far are written and then
    /// all of them go, and the next record starts a new file. `Ok(false)` when no log is attached, so
    /// the caller clears the folder itself.
    pub fn clear(&self) -> std::io::Result<bool> {
        if !self.is_attached() {
            return Ok(false);
        }
        let sender = self.sender()?;
        let (reply, result) = mpsc::sync_channel(1);
        sender
            .send(WriterCommand::Clear(reply))
            .map_err(|_| channel_error(mpsc::RecvError))?;
        result.recv().map_err(channel_error)??;
        Ok(true)
    }

    /// Changes the level of the attached log at once, and the size it may take with it.
    pub fn set_level(&self, level: LogLevel) -> std::io::Result<()> {
        let mut guard = self.lock();
        let Some(attached) = guard.as_mut() else {
            return Ok(());
        };
        attached.level = level;
        let session = attached.session.clone();
        self.level.store(code(level), Ordering::Release);
        drop(guard);
        let sender = self.sender().inspect_err(|_| self.failed())?;
        let (reply, result) = mpsc::sync_channel(1);
        if sender
            .send(WriterCommand::SetLimits {
                limits: level.limits(),
                session,
                reply,
            })
            .is_err()
        {
            self.failed();
            return Err(channel_error(mpsc::RecvError));
        }
        match result.recv().map_err(channel_error)? {
            Ok(()) => Ok(()),
            Err(error) => {
                self.failed();
                Err(error)
            }
        }
    }

    pub fn session(&self) -> Option<String> {
        self.lock()
            .as_ref()
            .map(|attached| attached.session.clone())
    }

    /// What an attempt may log now. Non-blocking because a panic hook can run while the caller
    /// holds this lock; logging that panic into the same mutex would deadlock.
    // The logger's own lock, taken without blocking: `crate::locks` has no `try_lock` and would
    // log while holding it (ADR 0033).
    #[allow(clippy::disallowed_methods)]
    pub fn try_session(&self) -> Option<String> {
        match self.attached.try_lock() {
            Ok(attached) => attached.as_ref().map(|active| active.session.clone()),
            Err(TryLockError::Poisoned(error)) => error
                .into_inner()
                .as_ref()
                .map(|active| active.session.clone()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    pub fn is_attached(&self) -> bool {
        self.level.load(Ordering::Acquire) != DETACHED
    }

    /// Whether the last write or the attachment failed.
    pub fn unwritable(&self) -> bool {
        self.shared.unwritable.load(Ordering::Acquire)
    }

    /// Writes one record of the backend.
    pub fn write_record(&self, level: Level, origin: &str, message: &str) {
        self.write(None, level, origin, message);
    }

    /// Writes one record of the interface, if `session` is the token of the vault that is
    /// attached now; a message queued for an earlier vault is dropped (FR-007).
    pub fn write_ui(&self, session: &str, level: Level, message: &str) {
        self.write(Some(session), level, UI_ORIGIN, message);
    }

    fn write(&self, session: Option<&str>, level: Level, origin: &str, message: &str) {
        // Jiff can report a failed local-time lookup through the log facade. Drop that nested
        // record instead of asking Jiff for another timestamp recursively.
        let Some(_write_guard) = SinkWriteGuard::enter() else {
            return;
        };
        let session = {
            let guard = self.lock();
            let Some(attached) = guard.as_ref() else {
                return;
            };
            if session.is_some_and(|token| token != attached.session) {
                return;
            }
            if !attached.level.allows(origin, level) {
                return;
            }
            attached.session.clone()
        };
        let line = format_record(now(), level, origin, message);
        let sender = self
            .writer_slot()
            .as_ref()
            .map(|writer| writer.sender.clone());
        if let Some(sender) = sender {
            match sender.try_send(WriterCommand::Write {
                session,
                line,
                reply: None,
            }) {
                Ok(()) => {}
                Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => self.failed(),
            }
        }
    }

    /// Writes and acknowledges one panic location, but only if `session` is still attached.
    pub(crate) fn write_session_sync(
        &self,
        session: &str,
        level: Level,
        origin: &str,
        message: &str,
    ) -> bool {
        let Some(_write_guard) = SinkWriteGuard::enter() else {
            return false;
        };
        let active = {
            let guard = self.lock();
            let Some(attached) = guard.as_ref() else {
                return false;
            };
            attached.session == session && attached.level.allows(origin, level)
        };
        if !active {
            return false;
        }
        let Some(sender) = self
            .writer_slot()
            .as_ref()
            .map(|writer| writer.sender.clone())
        else {
            return false;
        };
        let (reply, result) = mpsc::sync_channel(1);
        match sender.try_send(WriterCommand::Write {
            session: session.to_owned(),
            line: format_record(now(), level, origin, message),
            reply: Some(reply),
        }) {
            Ok(()) => result
                .recv_timeout(PANIC_WRITE_WAIT)
                .is_ok_and(|written| written.is_ok()),
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.failed();
                false
            }
        }
    }

    /// Waits for queued records to reach the file: before a copy of the log is taken, and in the
    /// tests that inspect the file directly.
    pub(crate) fn flush_sync(&self) {
        let Ok(sender) = self.sender() else { return };
        let (reply, result) = mpsc::sync_channel(1);
        if sender.send(WriterCommand::Flush(Some(reply))).is_ok() {
            let _ = result.recv();
        }
    }

    fn ensure_writer(&self) -> std::io::Result<()> {
        let mut slot = self.writer_slot();
        if slot.is_some() {
            return Ok(());
        }
        let (sender, receiver) = mpsc::sync_channel(QUEUE_CAPACITY);
        let shared = Arc::clone(&self.shared);
        let thread = thread::Builder::new()
            .name("diagnostic-log-writer".into())
            .spawn(move || writer_loop(receiver, shared))?;
        *slot = Some(Writer {
            sender,
            thread: Some(thread),
        });
        Ok(())
    }

    fn sender(&self) -> std::io::Result<SyncSender<WriterCommand>> {
        self.ensure_writer()?;
        self.writer_slot()
            .as_ref()
            .map(|writer| writer.sender.clone())
            .ok_or_else(|| std::io::Error::other("diagnostic log writer is unavailable"))
    }

    fn failed(&self) {
        if !self.shared.unwritable.swap(true, Ordering::AcqRel) {
            if let Some(hook) = self.shared.on_unwritable.get() {
                hook();
            }
        }
    }

    // The logger's own locks recover without `crate::locks` (ADR 0033): its warning is logged
    // while the poisoned guard is held, and logging it would take the same lock again.
    #[allow(clippy::disallowed_methods)]
    fn lock(&self) -> MutexGuard<'_, Option<Attached>> {
        self.attached.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // See `lock`.
    #[allow(clippy::disallowed_methods)]
    fn writer_slot(&self) -> MutexGuard<'_, Option<Writer>> {
        self.writer.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for DiagnosticSink {
    fn default() -> Self {
        Self::new()
    }
}

impl Log for DiagnosticSink {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        match self.level.load(Ordering::Acquire) {
            STANDARD => LogLevel::Standard.allows(metadata.target(), metadata.level()),
            VERBOSE => LogLevel::Verbose.allows(metadata.target(), metadata.level()),
            _ => false,
        }
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
            self.write_record(record.level(), record.target(), &record.args().to_string());
        }
    }

    fn flush(&self) {
        let sender = self
            .writer_slot()
            .as_ref()
            .map(|writer| writer.sender.clone());
        if let Some(sender) = sender {
            let _ = sender.try_send(WriterCommand::Flush(None));
        }
    }
}

fn channel_error(_: std::sync::mpsc::RecvError) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::BrokenPipe,
        "diagnostic log writer stopped",
    )
}

fn code(level: LogLevel) -> u8 {
    match level {
        LogLevel::Standard => STANDARD,
        LogLevel::Verbose => VERBOSE,
    }
}

fn now() -> DateTime {
    jiff::Zoned::now().datetime()
}

/// `[2026-11-21][07:02:02.123][WARN][origin] message`. A message of several lines (a stack) stays
/// one record: every line after the first starts with four spaces (see `contracts/log-format.md`).
pub fn format_record(at: DateTime, level: Level, origin: &str, message: &str) -> String {
    let mut prefix = format!(
        "[{:04}-{:02}-{:02}][{:02}:{:02}:{:02}.{:03}][{}][{origin}] ",
        at.year(),
        at.month(),
        at.day(),
        at.hour(),
        at.minute(),
        at.second(),
        at.subsec_nanosecond() / 1_000_000,
        level.as_str(),
    );
    if prefix.len() >= MAX_RECORD {
        let mut end = MAX_RECORD - 1;
        while !prefix.is_char_boundary(end) {
            end -= 1;
        }
        prefix.truncate(end);
    }
    let message = message.replace("\r\n", "\n").replace('\r', "\n");
    let body = message.replace('\n', "\n    ");
    let budget = MAX_RECORD.saturating_sub(prefix.len() + 1);
    let body = if body.len() <= budget {
        body
    } else if budget < CUT.len() {
        String::new()
    } else {
        let content_budget = budget.saturating_sub(CUT.len());
        let mut content = String::new();
        let mut used = 0;
        for character in message.chars() {
            let bytes = character.len_utf8() + usize::from(character == '\n') * 4;
            if used + bytes > content_budget {
                break;
            }
            content.push(character);
            used += bytes;
        }
        let mut body = content.replace('\n', "\n    ");
        body.push_str(CUT);
        body
    };
    format!("{prefix}{body}")
}

#[cfg(test)]
#[path = "sink_tests.rs"]
mod tests;
