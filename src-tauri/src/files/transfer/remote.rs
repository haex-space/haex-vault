//! Transfers between sources (spec 044 US5, FR-018 to FR-020, FR-025): up from the device to a
//! storage, down from a storage, within one bucket and between storages. Runs on a blocking thread
//! like [`super::local`], with the same [`Hooks`] (conflict question, progress, cancel); each call
//! to a provider goes through the runtime's `block_on`.
//!
//! - Up: a file under [`PART`] in one `put`, a larger one in parts of [`PART`]; a cancel or a
//!   failure aborts the upload, so no part stays at the provider (FR-020).
//! - Down: into a part file beside the target, renamed at the end, as on the device.
//! - Within one bucket the provider copies; between storages the bytes stream through haex-vault, never
//!   more than one part in memory.
//! - A network error is tried again after 1, 2 and 4 seconds, then the transfer fails and can be
//!   started again (FR-025).
//! - A copy from another device into a folder of this one waits for it instead (spec 125 FR-012).
//! - Such a copy can go on after the vault was closed ([`keep`], spec 125 FR-016).
//! - A folder onto a folder merges; only files ask about a taken name.

use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::runtime::Handle;
use tokio::time::Instant;

use super::entries::sync_folder;
use super::local::{Hooks, Outcome, Totals};
use super::{ConflictChoice, TransferOp, TransferProgress};
use crate::files::local::ops::io_error;
use crate::files::storage_source::storage_error;
use crate::files::{FilesError, FilesErrorCode};
use crate::remote_storage::StorageError;

/// The size of an upload's parts, and the largest file sent in one `put`.
pub const PART: usize = 8 * 1024 * 1024;

/// The waits before trying a call again (FR-025).
pub const RETRIES: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// How long one call may take; a part of 8 MiB on a slow line needs a while.
pub(super) const CALL: Duration = Duration::from_secs(5 * 60);

pub(super) use keep::Keep;
use keep::Keeper;
use place::Place;
pub use resume::WAITS;

pub use super::remote_plan::{prepare_remote, Plan, RemoteJob, Side};
use super::remote_plan::{remove_empty, EncSource, EncTarget, Item};

fn soon() -> Instant {
    Instant::now() + CALL
}

/// Why a transfer stopped early.
enum Stop {
    Cancelled,
    /// The name at the target was taken meanwhile, and the answer was to leave the file out.
    Skipped,
    Failed(FilesError),
}

impl From<FilesError> for Stop {
    fn from(error: FilesError) -> Self {
        Self::Failed(error)
    }
}

/// The running state of a transfer.
struct Run<'h, 'a> {
    job: &'h RemoteJob,
    handle: &'h Handle,
    retries: &'h [Duration],
    hooks: &'h mut Hooks<'a>,
    /// The target when it is in an encrypted folder (spec 048).
    target: Option<&'h EncTarget>,
    totals: Totals,
    done: Totals,
    for_all: Option<ConflictChoice>,
    /// Folders a move out of encrypted folders leaves, for the end.
    emptied: Vec<EncSource>,
    /// Notes how far a copy is, for the time after the vault was closed (spec 125 US4).
    keeper: Option<Keeper>,
    /// The target of a copy that can be noted: only folders below it are made.
    below: Option<&'h Path>,
}

/// Runs a prepared job to its end; `retries` are the waits before trying a call again.
pub fn run_remote(
    job: &RemoteJob,
    plan: &Plan,
    handle: &Handle,
    retries: &[Duration],
    hooks: Hooks<'_>,
) -> Outcome {
    run_kept(job, plan, handle, retries, hooks, None)
}

/// [`run_remote`]; with `keep` a copy from another device goes on where an earlier session left it,
/// and can go on once more after the vault was closed.
pub(super) fn run_kept(
    job: &RemoteJob,
    plan: &Plan,
    handle: &Handle,
    retries: &[Duration],
    mut hooks: Hooks<'_>,
    keep: Option<Keep>,
) -> Outcome {
    // Also when it cannot be noted: a target that is gone is not made anew.
    let below = keep.as_ref().and_then(|_| keep::keepable(job, plan));
    let keeper = match keep.map(|keep| Keeper::begin(keep, job, plan)).transpose() {
        Ok(keeper) => keeper.flatten(),
        Err(error) => return Outcome::Failed(error),
    };
    let mut run = Run {
        job,
        handle,
        retries,
        hooks: &mut hooks,
        target: plan.target.as_ref(),
        totals: plan.totals,
        done: Totals::default(),
        for_all: None,
        emptied: Vec::new(),
        keeper,
        below: below.map(|_| Path::new(&job.target)),
    };
    let mut result = run.items(&plan.items);
    // A move leaves the device folders it emptied behind; they go too.
    if result.is_ok() && job.op == TransferOp::Move && matches!(job.from, Side::Device) {
        for folder in &plan.folders {
            remove_empty(folder);
        }
    }
    if result.is_ok() && !run.emptied.is_empty() {
        result = run.finish_move();
    }
    if let Some(keeper) = run.keeper.take() {
        keeper.end(result.is_ok());
    }
    match result {
        Ok(()) | Err(Stop::Skipped) => Outcome::Done,
        Err(Stop::Cancelled) => Outcome::Cancelled,
        Err(Stop::Failed(error)) => Outcome::Failed(error),
    }
}

impl Run<'_, '_> {
    fn check(&self) -> Result<(), Stop> {
        if self.hooks.cancel.is_cancelled() {
            Err(Stop::Cancelled)
        } else {
            Ok(())
        }
    }

    fn report(&mut self) {
        (self.hooks.progress)(TransferProgress {
            items_done: self.done.items,
            items_total: self.totals.items,
            bytes_done: self.done.bytes,
            bytes_total: self.totals.bytes,
        });
    }

    /// Runs `call` until it works, trying a network failure again after each wait of `retries`.
    fn retried<T>(&self, mut call: impl FnMut() -> Result<T, StorageError>) -> Result<T, Stop> {
        let mut waits = self.retries.iter();
        loop {
            self.check()?;
            match call() {
                Ok(value) => return Ok(value),
                Err(error @ (StorageError::Network | StorageError::TimedOut)) => {
                    let Some(wait) = waits.next() else {
                        return Err(Stop::Failed(storage_error(error)));
                    };
                    let until = std::time::Instant::now() + *wait;
                    while std::time::Instant::now() < until {
                        self.check()?;
                        std::thread::sleep(Duration::from_millis(50).min(*wait));
                    }
                }
                Err(error) => return Err(Stop::Failed(storage_error(error))),
            }
        }
    }

    fn items(&mut self, items: &[Item]) -> Result<(), Stop> {
        let finished = self.keeper.as_ref().map_or(0, Keeper::items_done);
        for (index, item) in items.iter().enumerate() {
            if index < finished {
                self.done.items += u64::from(!item.folder);
                self.done.bytes += item.size;
                continue;
            }
            self.item(item)?;
            if let Some(keeper) = &mut self.keeper {
                keeper.finished(index + 1);
            }
        }
        Ok(())
    }

    fn item(&mut self, item: &Item) -> Result<(), Stop> {
        self.check()?;
        if let Some(source) = item.encrypted.as_ref().filter(|source| source.relink) {
            return self.relink(item, source);
        }
        if item.folder {
            self.make_folder(item)?;
        } else {
            let before = self.done.bytes;
            let begun = self.keeper.as_ref().and_then(Keeper::current).cloned();
            if let Some(begun) = begun {
                match self.go_on(item, &begun) {
                    Err(Stop::Skipped) => {
                        self.done.bytes = before;
                        self.skipped(item);
                    }
                    went_on => {
                        went_on?;
                        self.done.items += 1;
                        self.report();
                    }
                }
                return Ok(());
            }
            let Some(place) = self.resolve(&item.rel)? else {
                self.skipped(item);
                return Ok(());
            };
            match self.send(item, &place) {
                // On this device only the source can have changed, which no choice of a name solves.
                Err(Stop::Failed(error))
                    if error.code == FilesErrorCode::Conflict
                        && !matches!(place, Place::Device { .. }) =>
                {
                    self.done.bytes = before;
                    if !self.after_conflict(item, place)? {
                        self.skipped(item);
                        return Ok(());
                    }
                }
                Err(Stop::Skipped) => {
                    self.done.bytes = before;
                    self.skipped(item);
                    return Ok(());
                }
                sent => sent?,
            }
            self.done.items += 1;
            self.report();
        }
        if self.job.op == TransferOp::Move {
            self.remove_source(item)?;
        }
        Ok(())
    }

    fn skipped(&mut self, item: &Item) {
        self.done.items += 1;
        self.done.bytes += item.size;
        self.report();
    }

    /// The target changed while the file went up (spec 056 FR-036, research R7): the question as
    /// for a taken name; "Ersetzen" sends again over what is there now, "Beide behalten" under a
    /// free name. Returns whether the file was sent. A second conflict ends the transfer.
    /// `ponytail:` between the question and the new `begin_upload` the target is not checked; the
    /// upgrade is a version in the `ObjectStore` trait itself.
    fn after_conflict(&mut self, item: &Item, place: Place) -> Result<bool, Stop> {
        let name = item.rel.last().cloned().unwrap_or_default();
        let choice = self.choose(&name)?;
        let place = match (choice, place) {
            (ConflictChoice::Skip, _) => return Ok(false),
            (ConflictChoice::KeepBoth, Place::Key(key)) => Place::Key(self.free_key(&key)?),
            (_, place) => place,
        };
        self.send(item, &place)?;
        Ok(true)
    }

    fn make_folder(&mut self, item: &Item) -> Result<(), Stop> {
        match self.place_of(&item.rel, true)? {
            Place::Encrypted(rel) => {
                self.encrypted_folder(&rel)?;
            }
            Place::Device { path, .. } => {
                self.make_folders(&path)?;
                if let (true, Some(folder)) = (self.keeper.is_some(), path.parent()) {
                    sync_folder(folder);
                }
            }
            Place::Key(key) => {
                if !self.taken(&Place::Key(key.clone()))? {
                    let files = self.target_storage().expect("a key is on a storage");
                    self.retried(|| {
                        self.handle.block_on(files.store().put(
                            files.access(),
                            &key,
                            Vec::new(),
                            soon(),
                        ))
                    })?;
                }
            }
        }
        Ok(())
    }

    fn send(&mut self, item: &Item, place: &Place) -> Result<(), Stop> {
        if item.encrypted.is_some() || matches!(place, Place::Encrypted(_)) {
            return self.send_encrypted(item, place);
        }
        match (&self.job.from, place) {
            (Side::Device, Place::Key(key)) => {
                let mut file = std::fs::File::open(&item.from)
                    .map_err(|error| io_error(error, Path::new(&item.from)))?;
                self.upload(key, &mut |buf| file.read(buf))
            }
            (Side::Storage(from), Place::Device { path, replace }) => {
                let from = Arc::clone(from);
                self.download(path, *replace, |run, part| {
                    run.fetch(&from, &item.from, item.size, part)
                })
            }
            (Side::Storage(from), Place::Key(key)) => {
                let from = Arc::clone(from);
                let to = self.target_storage().expect("a key is on a storage");
                // Within one bucket the provider copies, when it can (spec 050 research R8).
                if from.access().location == to.access().location
                    && from.store().copies_on_provider(from.access())
                {
                    self.retried(|| {
                        self.handle.block_on(from.store().copy(
                            from.access(),
                            &item.from,
                            key,
                            soon(),
                        ))
                    })?;
                    self.done.bytes += item.size;
                    return Ok(());
                }
                let mut reader = self.retried(|| {
                    self.handle.block_on(from.store().get_range(
                        from.access(),
                        &item.from,
                        0,
                        item.size,
                        soon(),
                    ))
                })?;
                let handle = self.handle.clone();
                self.upload(key, &mut |buf| handle.block_on(reader.read(buf)))
            }
            _ => Err(Stop::Failed(FilesError::new(
                FilesErrorCode::Unsupported,
                "device to device runs as a local transfer",
            ))),
        }
    }

    /// After a move: the source goes (a device file for good, an object of a storage, a file of
    /// an encrypted folder with its versions).
    fn remove_source(&mut self, item: &Item) -> Result<(), Stop> {
        if let Some(source) = &item.encrypted {
            return self.remove_encrypted(source);
        }
        match &self.job.from {
            Side::Device => {
                if !item.folder {
                    std::fs::remove_file(&item.from)
                        .map_err(|error| io_error(error, Path::new(&item.from)))?;
                }
                Ok(())
            }
            Side::Storage(files) => self.retried(|| {
                self.handle
                    .block_on(files.store().delete(files.access(), &item.from, soon()))
            }),
        }
    }
}

#[path = "remote_download.rs"]
mod download;
#[path = "remote_encrypted.rs"]
mod encrypted;
#[path = "remote_encrypted_move.rs"]
mod encrypted_move;
#[path = "remote_keep.rs"]
mod keep;
#[path = "remote_place.rs"]
mod place;
#[path = "remote_resume.rs"]
mod resume;
#[path = "remote_upload.rs"]
mod upload;

#[cfg(test)]
#[path = "remote_sftp_tests.rs"]
mod sftp_tests;
#[cfg(test)]
#[path = "remote_tests.rs"]
mod tests;
