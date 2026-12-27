//! Keeping a copy for the time after the vault was closed (spec 125 US4, research R8). While a copy
//! from another device into a folder of this one runs, its row says how far it is; a copy whose row is
//! there already goes on where that row ends; one that cannot be read fails, or it would stay behind.
//!
//! Only the closing of the vault leaves the partial data and the row. When the copy is done, cancelled
//! or failed, both go. A write of the row that fails never stops the copy: then less is kept.

use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::super::interrupted::{self, hash_of, open_part, Current, Interrupted, LastStep, State};
use super::super::local::WaitNews;
use super::super::remote_plan::{Item, Plan, RemoteJob, Side};
use super::super::{ConflictChoice, TransferOp};
use super::{resume, Place, Run, Stop, PART};
use crate::diagnostic_log::now_ms;
use crate::file_sync::place_device::hex;
use crate::files::local::ops::io_error;
use crate::files::transfer::entries::{entry_name, free_name, sync_folder};
use crate::files::{FilesError, FilesErrorCode};
use crate::remote_storage::Protocol;
use crate::vault_gate::VaultDb;

/// What a transfer needs to be kept.
pub struct Keep {
    pub db: VaultDb,
    pub device: Uuid,
    /// The transfer's id.
    pub id: String,
    /// Cancelled when the vault closes, unlike the token of a transfer the user cancels.
    pub closing: CancellationToken,
    /// Cancelled when the user cancels the transfer; that holds also when the vault closes then.
    pub given_up: CancellationToken,
}

/// The row of a running copy.
pub(super) struct Keeper {
    keep: Keep,
    target: PathBuf,
    state: State,
    /// Whether the row names the part file of the current file.
    noted: bool,
}

/// How far a part file of an earlier session is of use.
pub(super) struct Kept {
    pub(super) file: File,
    pub(super) offset: u64,
    pub(super) etag: Option<String>,
    pub(super) hasher: Sha256,
}

/// Whether a job is kept: a copy of another device into an ordinary folder of this one.
pub(super) fn keepable(job: &RemoteJob, plan: &Plan) -> Option<String> {
    let (TransferOp::Copy, Side::Storage(from), Side::Device) = (job.op, &job.from, &job.to) else {
        return None;
    };
    let location = &from.access().location;
    let plain = plan.items.iter().all(|item| item.encrypted.is_none());
    (location.protocol == Protocol::Peer && plain).then(|| location.endpoint.clone())
}

impl Keeper {
    /// The row of the job: the one an earlier session left, or a new one.
    pub(super) fn begin(
        keep: Keep,
        job: &RemoteJob,
        plan: &Plan,
    ) -> Result<Option<Self>, FilesError> {
        let Some(source_id) = keepable(job, plan) else {
            return Ok(None);
        };
        let found = keep
            .db
            .read_blocking(|q| interrupted::load(q, keep.device, &keep.id));
        let state = match found {
            Ok(Some(copy)) => Some(copy.state),
            Ok(None) => None,
            Err(error) => {
                log::warn!("files: could not read an interrupted copy: {error}");
                return Err(FilesError::new(
                    FilesErrorCode::Unsupported,
                    "the interrupted copies are not available",
                ));
            }
        };
        if state.is_none() {
            let copy = Interrupted {
                id: keep.id.clone(),
                source_id,
                target: job.target.clone(),
                items: plan.items.clone(),
                state: State::default(),
            };
            let written = keep
                .db
                .write_blocking(|tx| interrupted::insert(tx, keep.device, &copy, now_ms()));
            if let Err(error) = written {
                log::warn!("files: a copy cannot be kept for later: {error}");
                return Ok(None);
            }
        }
        Ok(Some(Self {
            keep,
            target: PathBuf::from(&job.target),
            // What was read from the row is in it.
            noted: state.is_some(),
            state: state.unwrap_or_default(),
        }))
    }

    /// How many items an earlier session finished.
    pub(super) fn items_done(&self) -> usize {
        self.state.items_done
    }

    /// Whether the vault closes on a copy the user still wants.
    pub(super) fn closing(&self) -> bool {
        self.keep.closing.is_cancelled() && !self.keep.given_up.is_cancelled()
    }

    fn save(&mut self) {
        let written = self
            .keep
            .db
            .write_blocking(|tx| interrupted::save(tx, &self.keep.id, &self.state, now_ms()));
        match written {
            Ok(()) => self.noted = true,
            Err(error) => log::warn!("files: could not note how far a copy is: {error}"),
        }
    }

    /// `items` are finished; written with the next file, or at the end.
    pub(super) fn finished(&mut self, items: usize) {
        self.state = State {
            items_done: items,
            current: None,
        };
    }

    /// The file that was begun and is not finished; before a file begins, only one an earlier session
    /// was at.
    pub(super) fn current(&self) -> Option<&Current> {
        self.state.current.as_ref()
    }

    /// The copy writes `part` for `place`.
    fn begin_file(&mut self, place: &Path, part: &Path) {
        self.state.current = Some(Current {
            place: place.to_path_buf(),
            part: part.to_path_buf(),
            etag: None,
            checkpoint: 0,
            part_sha256: None,
            last_step: None,
        });
        self.noted = false;
        self.save();
    }

    /// The first `bytes` of the part file, of the version `etag`, are safely on the disk; `sha256` is
    /// their hash.
    fn checkpoint(&mut self, etag: Option<&str>, bytes: u64, sha256: Option<String>) {
        if let Some(current) = &mut self.state.current {
            current.etag = etag.map(str::to_owned);
            current.checkpoint = bytes;
            current.part_sha256 = sha256;
            current.last_step = None;
            self.save();
        }
    }

    /// The complete part file gets the name `path` next.
    fn last_step(&mut self, path: &Path, size: u64, sha256: &str) {
        if let Some(current) = &mut self.state.current {
            current.last_step = Some(LastStep {
                path: path.to_path_buf(),
                size,
                sha256: sha256.to_owned(),
            });
            self.save();
        }
    }

    /// The end of the copy: only a closed vault leaves the row and the part file. A copy can end with
    /// a part file before its download began, at the question about a taken name.
    pub(super) fn end(mut self, complete: bool) {
        if !complete && self.closing() {
            self.save();
            // Cancelled while the row was written, it is not wanted any more.
            if self.closing() {
                return;
            }
        }
        // The drive may only be unplugged; what is there of the copy goes on once it is back.
        if !complete && !self.keep.given_up.is_cancelled() && !self.target.is_dir() {
            log::warn!("files: the target folder of a copy is gone; the copy stays listed");
            return;
        }
        if let Some(current) = self.current() {
            if let Err(error) = interrupted::remove_part(current, &self.target) {
                log::warn!(
                    "files: the partial data of a copy stays, to be discarded later: {error}"
                );
                return;
            }
        }
        let removed = self
            .keep
            .db
            .write_blocking(|tx| interrupted::remove(tx, &self.keep.id));
        if let Err(error) = removed {
            log::warn!("files: could not forget an ended copy: {error}");
        }
    }
}

/// The bytes a download wrote, for the row.
pub(super) struct Progress {
    hasher: Sha256,
    written: u64,
    /// What the last checkpoint covers.
    safe: u64,
}

/// Makes the folders between `target` and `folder`, but never `target` itself.
fn make_below(target: &Path, folder: &Path) -> std::io::Result<()> {
    if !target.is_dir() {
        return Err(ErrorKind::NotFound.into());
    }
    let below = folder
        .strip_prefix(target)
        .map_err(|_| ErrorKind::InvalidInput)?;
    let mut at = target.to_path_buf();
    for name in below {
        at.push(name);
        match std::fs::create_dir(&at) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists && at.is_dir() => {}
            made => made?,
        }
    }
    Ok(())
}

impl Run<'_, '_> {
    /// The part file for `place`: the one an earlier session began, or `new`, which is noted.
    pub(super) fn part_for(&mut self, place: &Path, new: PathBuf) -> PathBuf {
        let Some(keeper) = &mut self.keeper else {
            return new;
        };
        if let Some(current) = keeper.current() {
            return current.part.clone();
        }
        keeper.begin_file(place, &new);
        new
    }

    /// Makes `folder` with those above it. A copy that can be noted makes only those below its target: a
    /// target that is not there is on a drive that is gone, and nothing belongs in its place.
    pub(super) fn make_folders(&self, folder: &Path) -> Result<(), Stop> {
        let made = match self.below {
            Some(target) => make_below(target, folder),
            None => std::fs::create_dir_all(folder),
        };
        made.map_err(|error| Stop::Failed(io_error(error, folder)))
    }

    /// Whether what is there of a file stays although its copy stopped: only a part file the row names,
    /// as nothing could find another one again.
    pub(super) fn keeps_part(&mut self) -> bool {
        let Some(keeper) = self.keeper.as_mut().filter(|keeper| keeper.closing()) else {
            return false;
        };
        if !keeper.noted {
            keeper.save();
        }
        keeper.noted
    }

    /// Deletes the part file of a file that needs it no longer. A copy that is noted fails when it
    /// cannot go: only while its row names the part file can it still be deleted later.
    pub(super) fn drop_part(&self, part: &Path) -> Result<(), Stop> {
        match std::fs::remove_file(part) {
            Err(error) if self.keeper.is_some() && error.kind() != ErrorKind::NotFound => {
                Err(Stop::Failed(io_error(error, part)))
            }
            _ => Ok(()),
        }
    }

    /// What an earlier session noted of `part`, if it had read all of it. The source is not asked
    /// again: this is the file as it was read, and only its name is missing.
    pub(super) fn complete_part(&self, part: &Path) -> Result<Option<Complete>, Stop> {
        let step = self
            .keeper
            .as_ref()
            .and_then(Keeper::current)
            .and_then(|current| current.last_step.as_ref());
        let Some(step) = step else {
            return Ok(None);
        };
        // One with a second name starts again: the finished file would share its bytes.
        if open_part(File::options().read(true), part).is_none() {
            return Ok(None);
        }
        Ok(step.is_at(part, || self.check())?.then(|| Complete {
            size: step.size,
            sha256: step.sha256.clone(),
        }))
    }

    /// Opens the part file of an earlier session, cut to its checkpoint. `None` when the copy has to
    /// start this file again: the part file is gone, too short, was changed or has a second
    /// name, or its version is not known.
    pub(super) fn reopen(&mut self, part: &Path) -> Result<Option<Kept>, Stop> {
        let Some(current) = self.keeper.as_ref().and_then(Keeper::current).cloned() else {
            return Ok(None);
        };
        let found = open_part(File::options().read(true).write(true), part);
        let size = found.as_ref().map_or(0, |(_, size)| *size);
        let usable = current.checkpoint > 0 && current.etag.is_some() && size >= current.checkpoint;
        let Some((mut file, _)) = found.filter(|_| usable) else {
            if current.checkpoint > 0 || size > 0 {
                resume::tell(self, WaitNews::Restarted);
            }
            return Ok(None);
        };
        // Nothing of the file is changed before its bytes are known to be the copy's own.
        let hasher = hash_of(&mut (&mut file).take(current.checkpoint), part, || {
            self.check()
        })?;
        if current.part_sha256 != Some(hex(&hasher.clone().finalize())) {
            resume::tell(self, WaitNews::Restarted);
            return Ok(None);
        }
        file.set_len(current.checkpoint)
            .and_then(|()| file.seek(SeekFrom::End(0)))
            .map_err(|error| Stop::Failed(io_error(error, part)))?;
        Ok(Some(Kept {
            file,
            offset: current.checkpoint,
            etag: current.etag,
            hasher,
        }))
    }

    /// Goes on with the file an earlier session was at, at the place it had. A name that is taken there
    /// asks again: the answer of the earlier session was for what was there then.
    pub(super) fn go_on(&mut self, item: &Item, current: &Current) -> Result<(), Stop> {
        if self.already_placed(current)? {
            self.done.bytes += item.size;
            return Ok(());
        }
        // The name it was about to get, which can be the answer to a question of the earlier session.
        let named = current.last_step.as_ref().map(|step| &step.path);
        let (mut path, mut replace) = (named.unwrap_or(&current.place).clone(), false);
        if std::fs::symlink_metadata(&path).is_ok() {
            let name = entry_name(&path)?.to_string_lossy().into_owned();
            let place = Place::Device {
                path: path.clone(),
                replace,
            };
            match self.choose_for(&name, &place)? {
                ConflictChoice::Skip => {
                    self.drop_part(&current.part)?;
                    return Err(Stop::Skipped);
                }
                ConflictChoice::Replace => replace = true,
                ConflictChoice::KeepBoth => {
                    path = free_name(path.parent().unwrap_or(&path), &name);
                }
            }
        }
        self.send(item, &Place::Device { path, replace })
    }

    /// Whether the file already has its name: the app ended between the two last steps. A leftover
    /// part file then goes.
    fn already_placed(&mut self, current: &Current) -> Result<bool, Stop> {
        let Some(step) = &current.last_step else {
            return Ok(false);
        };
        if !step.is_at(&step.path, || self.check())? {
            return Ok(false);
        }
        self.drop_part(&current.part)?;
        self.written.add(&step.path.to_string_lossy());
        // The app may have ended before it did this, and the row counts the file as done next.
        if let Some(folder) = step.path.parent() {
            sync_folder(folder);
        }
        Ok(true)
    }
}

impl Progress {
    /// A download that goes on after `written` bytes with the hash `hasher`; `None` when nothing is
    /// noted.
    pub(super) fn new(run: &Run<'_, '_>, written: u64, hasher: Option<Sha256>) -> Option<Self> {
        run.keeper.as_ref()?;
        Some(Self {
            hasher: hasher.unwrap_or_default(),
            written,
            safe: written,
        })
    }

    /// The source starts the file again.
    pub(super) fn restart(&mut self, run: &mut Run<'_, '_>) {
        (self.hasher, self.written, self.safe) = (Sha256::new(), 0, 0);
        if let Some(keeper) = &mut run.keeper {
            keeper.checkpoint(None, 0, None);
        }
    }

    /// `bytes` were written to `out`; every [`PART`] they are made safe and noted (FR-015). Bytes of
    /// a version the source cannot name are of no use later.
    pub(super) fn wrote(
        &mut self,
        run: &mut Run<'_, '_>,
        out: &File,
        bytes: &[u8],
        etag: Option<&str>,
    ) -> std::io::Result<()> {
        self.hasher.update(bytes);
        self.written += bytes.len() as u64;
        if self.written - self.safe >= PART as u64 {
            self.make_safe(run, out, etag)?;
        }
        Ok(())
    }

    /// Makes what was written safe and notes it, also when the vault closes.
    pub(super) fn make_safe(
        &mut self,
        run: &mut Run<'_, '_>,
        out: &File,
        etag: Option<&str>,
    ) -> std::io::Result<()> {
        let first = self.safe == 0;
        self.safe = self.written;
        let Some(keeper) = run.keeper.as_mut().filter(|_| etag.is_some()) else {
            return Ok(());
        };
        out.sync_data()?;
        let folder = keeper.current().and_then(|file| file.part.parent());
        if let (true, Some(folder)) = (first, folder) {
            sync_folder(folder);
        }
        keeper.checkpoint(
            etag,
            self.written,
            Some(hex(&self.hasher.clone().finalize())),
        );
        Ok(())
    }

    /// The size and hash of the complete file.
    pub(super) fn complete(self) -> Complete {
        Complete {
            size: self.written,
            sha256: hex(&self.hasher.finalize()),
        }
    }
}

/// A complete part file.
pub(super) struct Complete {
    size: u64,
    sha256: String,
}

impl Complete {
    /// Notes that the part file gets the name `path` next.
    pub(super) fn before_name(&self, run: &mut Run<'_, '_>, path: &Path) {
        if let Some(keeper) = &mut run.keeper {
            keeper.last_step(path, self.size, &self.sha256);
        }
    }
}

#[cfg(test)]
#[path = "remote_keep_tests.rs"]
mod tests;
