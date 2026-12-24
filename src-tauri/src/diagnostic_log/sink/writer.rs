//! The background writer of a sink: its commands, its handle and the loop that appends the queued records to the file.

use super::super::rotation::{Limits, RotatingFile};
use super::Shared;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::Arc;
use std::thread::JoinHandle;

pub(super) enum WriterCommand {
    Attach {
        folder: std::path::PathBuf,
        limits: Limits,
        session: String,
        reply: SyncSender<std::io::Result<()>>,
    },
    SetLimits {
        limits: Limits,
        session: String,
        reply: SyncSender<std::io::Result<()>>,
    },
    Write {
        session: String,
        line: String,
        reply: Option<SyncSender<std::io::Result<()>>>,
    },
    Flush(Option<SyncSender<std::io::Result<()>>>),
    /// Empties the log: every record queued before this one is written first, then all go.
    Clear(SyncSender<std::io::Result<()>>),
    Detach(SyncSender<std::io::Result<()>>),
    Shutdown,
}

pub(super) struct Writer {
    pub(super) sender: SyncSender<WriterCommand>,
    pub(super) thread: Option<JoinHandle<()>>,
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.sender.send(WriterCommand::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(super) fn writer_loop(receiver: Receiver<WriterCommand>, shared: Arc<Shared>) {
    let mut attached: Option<(RotatingFile, String)> = None;
    let failed = || {
        if !shared.unwritable.swap(true, Ordering::AcqRel) {
            if let Some(hook) = shared.on_unwritable.get() {
                hook();
            }
        }
    };
    while let Ok(command) = receiver.recv() {
        match command {
            WriterCommand::Attach {
                folder,
                limits,
                session,
                reply,
            } => {
                if let Some((mut file, _)) = attached.take() {
                    let _ = file.flush();
                }
                let result = match RotatingFile::open(&folder, limits) {
                    Ok(file) => {
                        attached = Some((file, session));
                        shared.unwritable.store(false, Ordering::Release);
                        Ok(())
                    }
                    Err(error) => {
                        failed();
                        Err(error)
                    }
                };
                let _ = reply.send(result);
            }
            WriterCommand::SetLimits {
                limits,
                session,
                reply,
            } => {
                let result = match attached.as_mut() {
                    Some((file, active)) if *active == session => file.set_limits(limits),
                    _ => Ok(()),
                };
                if result.is_err() {
                    failed();
                }
                let _ = reply.send(result);
            }
            WriterCommand::Write {
                session,
                line,
                reply,
            } => {
                let (result, attempted_write) = match attached.as_mut() {
                    Some((file, active)) if *active == session => (file.write_line(&line), true),
                    _ => (
                        Err(std::io::Error::other("diagnostic log session changed")),
                        false,
                    ),
                };
                if result.is_ok() {
                    if shared.unwritable.swap(false, Ordering::AcqRel) {
                        if let Some(hook) = shared.on_writable.get() {
                            hook();
                        }
                    }
                    if let Some(hook) = shared.on_appended.get() {
                        hook();
                    }
                } else if attempted_write {
                    failed();
                }
                if let Some(reply) = reply {
                    let _ = reply.send(result);
                }
            }
            WriterCommand::Flush(reply) => {
                let result = attached.as_mut().map_or(Ok(()), |(file, _)| file.flush());
                if result.is_err() {
                    failed();
                }
                if let Some(reply) = reply {
                    let _ = reply.send(result);
                }
            }
            WriterCommand::Clear(reply) => {
                let result = attached.as_mut().map_or(Ok(()), |(file, _)| file.clear());
                if result.is_err() {
                    failed();
                }
                let _ = reply.send(result);
            }
            WriterCommand::Detach(reply) => {
                let result = attached.take().map_or(Ok(()), |(mut file, _)| file.flush());
                if result.is_err() {
                    failed();
                }
                let _ = reply.send(result);
            }
            WriterCommand::Shutdown => {
                if let Some((mut file, _)) = attached.take() {
                    let _ = file.flush();
                }
                break;
            }
        }
    }
}
