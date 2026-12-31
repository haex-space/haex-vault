//! One item of a transfer across sources: its way to the target and, for a move, the removal of
//! its source. A retry passes over what an earlier try moved already (FR-025).

use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

use super::keep::Keeper;
use super::{soon, Place, Run, Side, Stop};
use crate::files::encrypted::format::is_folder_prefix;
use crate::files::local::edit::check_copied_name;
use crate::files::local::ops::io_error;
use crate::files::storage_source::StorageFiles;
use crate::files::transfer::entries::sync_folder;
use crate::files::transfer::remote_plan::{Item, Plan};
use crate::files::transfer::{ConflictChoice, TransferOp};
use crate::files::{FilesError, FilesErrorCode};
use crate::locks::lock_or_recover;

/// Whether every name `item` creates may be made; it comes from a storage or another device, so this
/// also keeps it below the target.
fn check_names(item: &Item) -> Result<(), FilesError> {
    item.rel
        .iter()
        .filter(|part| !part.is_empty())
        .try_for_each(|part| check_copied_name(part).map(drop))
}

impl Run<'_, '_> {
    /// Transfers the items an earlier session did not finish.
    pub(super) fn items(&mut self, plan: &Plan) -> Result<(), Stop> {
        let finished = self.keeper.as_ref().map_or(0, Keeper::items_done);
        for (index, item) in plan.items.iter().enumerate() {
            if index < finished {
                self.finished_before(item)?;
                continue;
            }
            self.item_once(&plan.moved, index, item)?;
            if let Some(keeper) = &mut self.keeper {
                keeper.finished(index + 1);
            }
        }
        Ok(())
    }

    /// Counts an item an earlier session finished, and knows again what became of it: left out for
    /// its name, or written, so that another spelling of it does not replace it.
    fn finished_before(&mut self, item: &Item) -> Result<(), Stop> {
        if let Err(error) = check_names(item) {
            self.refused.get_or_insert(error);
        } else if !item.folder {
            if let Place::Device { path, .. } = self.place_of(&item.rel, false)? {
                self.written.add(&path.to_string_lossy());
            }
        }
        self.done.items += u64::from(!item.folder);
        self.done.bytes += item.size;
        Ok(())
    }

    /// Transfers `item` unless an earlier try of this transfer moved it; `moved` holds the
    /// positions of those items.
    fn item_once(
        &mut self,
        moved: &Mutex<HashSet<usize>>,
        index: usize,
        item: &Item,
    ) -> Result<(), Stop> {
        self.check()?;
        if lock_or_recover(moved).contains(&index) {
            // A folder of an encrypted folder it left still goes at the end.
            let left = item
                .encrypted
                .as_ref()
                .filter(|source| !source.relink && source.file().is_none());
            if let Some(source) = left {
                self.emptied.push(source.clone());
            }
            if !item.folder {
                self.skipped(item);
            }
            return Ok(());
        }
        if self.item(item)? {
            lock_or_recover(moved).insert(index);
        }
        Ok(())
    }

    /// Transfers `item`; whether a move took its source away.
    fn item(&mut self, item: &Item) -> Result<bool, Stop> {
        let refused = match check_names(item) {
            Err(error) => Err(error),
            Ok(()) if self.check_encrypted_names(&item.rel)? => {
                Err(FilesError::new(FilesErrorCode::Exists, "the name is taken"))
            }
            Ok(()) => Ok(()),
        };
        if let Err(error) = refused {
            if item.folder && matches!(self.job.from, Side::Device) {
                self.retained.insert(item.from.clone().into());
            }
            self.refused.get_or_insert(error);
            if !item.folder {
                self.skipped(item);
            }
            return Ok(false);
        }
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
                // Only a copy is kept, so no source goes.
                return Ok(false);
            }
            let Some(place) = self.resolve(&item.rel)? else {
                self.skipped(item);
                return Ok(false);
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
                        return Ok(false);
                    }
                }
                Err(Stop::Skipped) => {
                    self.done.bytes = before;
                    self.skipped(item);
                    return Ok(false);
                }
                sent => sent?,
            }
            self.done.items += 1;
            self.report();
        }
        let moves = self.job.op == TransferOp::Move;
        if moves {
            self.remove_source(item)?;
        }
        Ok(moves)
    }

    /// Refuses a place in an ordinary folder of a storage where an encrypted folder has one of
    /// the names on the way (spec 048): what is written there would be hidden behind it.
    fn check_encrypted_names(&self, rel: &[String]) -> Result<bool, Stop> {
        let Side::Storage(files) = &self.job.to else {
            return Ok(false);
        };
        // An encrypted target takes the names itself; the objects of a whole encrypted folder
        // (raw prefixes) are no names of the window.
        if self.target.is_some() || rel.iter().any(|part| is_folder_prefix(part)) {
            return Ok(false);
        }
        let path = rel.iter().filter(|part| !part.is_empty()).fold(
            self.job.target.trim_end_matches('/').to_owned(),
            |path, part| format!("{path}/{part}"),
        );
        self.named_encrypted(files, &path)
    }

    /// Whether an encrypted folder has `path` or a name on the way to it; an unreachable storage
    /// is asked again, like for every other call.
    pub(super) fn named_encrypted(&self, files: &StorageFiles, path: &str) -> Result<bool, Stop> {
        self.retried(|| match self.handle.block_on(files.named_encrypted(path)) {
            Err(error) if error.code == FilesErrorCode::Unreachable => {
                Err(crate::remote_storage::StorageError::Network)
            }
            result => Ok(result),
        })?
        .map_err(Stop::Failed)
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
        let choice = self.choose_for(&name, &place)?;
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
