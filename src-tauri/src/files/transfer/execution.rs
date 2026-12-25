//! The work a started transfer runs: the hooks for progress, pause and cancel, the local blocking part, deleting on a storage, the question about files leaving an encrypted folder, and the platform's way of removing.

use super::local;
use super::local::{Hooks, Job, Outcome, Removal, Totals, WaitNews, Waiting};
use super::pause::Pause;
use super::remote::{Plan, WAITS};
use super::{
    LeaveChoice, Leaving, TransferAnswer, TransferEvent, TransferProgress, ANSWER_POLL,
    PROGRESS_EVERY,
};
use crate::files::storage_source::StorageFiles;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Instant;
use tauri::ipc::Channel;
use tokio_util::sync::CancellationToken;

/// Deletes `paths` of a storage one after the other; the progress counts the entries.
pub(super) async fn delete_on_storage(
    files: &StorageFiles,
    paths: &[String],
    cancel: &CancellationToken,
    channel: &Channel<TransferEvent>,
) -> Outcome {
    let total = paths.len() as u64;
    for (done, path) in paths.iter().enumerate() {
        if cancel.is_cancelled() {
            return Outcome::Cancelled;
        }
        if let Err(error) = files.delete(path, cancel, &mut |_| {}).await {
            return if cancel.is_cancelled() {
                Outcome::Cancelled
            } else {
                Outcome::Failed(error)
            };
        }
        let _ = channel.send(TransferEvent::Progress {
            progress: TransferProgress {
                items_done: done as u64 + 1,
                items_total: total,
                bytes_done: 0,
                bytes_total: 0,
            },
        });
    }
    Outcome::Done
}

/// Asks the window once whether files may leave an encrypted folder for an ordinary folder of a
/// storage (spec 048 FR-019); true to go on. A retry after a yes does not ask again.
pub(super) fn confirm_leaving(
    plan: &Plan,
    cancel: &CancellationToken,
    send: &dyn Fn(TransferEvent),
    answered: &Receiver<(TransferAnswer, bool)>,
) -> bool {
    let count = plan.leaving();
    if count == 0 {
        return true;
    }
    send(TransferEvent::LeavesEncryption {
        leaves_encryption: Leaving { count },
    });
    loop {
        match answered.recv_timeout(ANSWER_POLL) {
            Ok((TransferAnswer::Leave(choice), _)) => {
                let go = choice == LeaveChoice::Proceed;
                if go {
                    plan.confirm_leaving();
                }
                return go;
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) if !cancel.is_cancelled() => {}
            Err(_) => return false,
        }
    }
}

/// The blocking part of a local job.
pub(super) fn work_local(
    job: &Job,
    totals: &Totals,
    removal: Removal,
    cancel: &CancellationToken,
    pause: &Pause,
    channel: &Channel<TransferEvent>,
    answered: &Receiver<(TransferAnswer, bool)>,
) -> Outcome {
    with_hooks(removal, cancel, pause, channel, answered, |hooks| {
        local::run(job, totals, hooks)
    })
}

/// Runs `work` with the hooks of a running transfer: progress at most every [`PROGRESS_EVERY`],
/// and the window asked about conflicts. The copy loops report after every chunk, so a pause waits
/// in the progress hook.
pub(super) fn with_hooks(
    removal: Removal,
    cancel: &CancellationToken,
    pause: &Pause,
    channel: &Channel<TransferEvent>,
    answered: &Receiver<(TransferAnswer, bool)>,
    work: impl FnOnce(Hooks<'_>) -> Outcome,
) -> Outcome {
    let mut last = Instant::now() - PROGRESS_EVERY;
    let mut progress = |progress: TransferProgress| {
        pause.wait(cancel);
        let finished = progress.items_done == progress.items_total;
        if finished || last.elapsed() >= PROGRESS_EVERY {
            last = Instant::now();
            let _ = channel.send(TransferEvent::Progress { progress });
        }
    };
    let mut ask = |name: &str| {
        let _ = channel.send(TransferEvent::Conflict {
            name: name.to_owned(),
        });
        loop {
            match answered.recv_timeout(ANSWER_POLL) {
                Ok((TransferAnswer::Name(choice), for_all)) => return Some((choice, for_all)),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) if !cancel.is_cancelled() => {}
                Err(_) => return None,
            }
        }
    };
    let mut tell = |news| {
        let _ = channel.send(match news {
            WaitNews::Waiting => TransferEvent::Waiting { waiting: true },
            WaitNews::Running => TransferEvent::Waiting { waiting: false },
            WaitNews::Restarted => TransferEvent::Restarted,
        });
    };
    work(Hooks {
        cancel,
        ask: &mut ask,
        progress: &mut progress,
        removal,
        rename: &|from, to| std::fs::rename(from, to),
        waiting: Some(Waiting {
            tell: &mut tell,
            waits: &WAITS,
        }),
    })
}

/// How a delete removes on this platform: the trash on desktops, for good on mobiles (FR-023).
pub fn platform_removal() -> Removal {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        Removal::Permanent
    } else {
        Removal::Trash
    }
}

/// Whether two paths are on one file system (a move between them is a rename).
pub fn same_device(a: &std::path::Path, b: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::symlink_metadata(a), std::fs::metadata(b)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev(),
            _ => true,
        }
    }
    #[cfg(not(unix))]
    {
        a.components().next() == b.components().next()
    }
}
