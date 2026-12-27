//! Where an entry of a transfer on this device goes when its name is taken (FR-021), and how
//! "Replace" puts it there.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::{free_name, remove, Removal, Run, Stop};
use crate::files::encrypted::redacted::Redacted;
use crate::files::local::ops::io_error;
use crate::files::transfer::entries::entry_name;
use crate::files::transfer::ConflictChoice;
use crate::files::FilesError;

/// What to do with a name at the target.
pub(super) enum Placement {
    /// Write to this path.
    At(PathBuf),
    /// Merge into the folder there.
    Merge(PathBuf),
    /// Write to this path in place of what is there ([`Run::replacing`]).
    Replace(PathBuf),
    Skip,
}

impl Run<'_, '_> {
    /// Where `source` goes in `folder`; asks when the name is taken.
    pub(super) fn place(
        &mut self,
        source: &Path,
        folder: &Path,
        name: &OsStr,
    ) -> Result<Placement, Stop> {
        let target = folder.join(name);
        if target == source {
            return Ok(Placement::At(free_name(folder, &name.to_string_lossy())));
        }
        let Ok(there) = std::fs::symlink_metadata(&target) else {
            return Ok(Placement::At(target));
        };
        let source_dir = std::fs::symlink_metadata(source).is_ok_and(|meta| meta.is_dir());
        if source_dir && there.is_dir() {
            return Ok(Placement::Merge(target));
        }
        // Another spelling of what this transfer wrote: both stay, whatever was answered for all.
        if self.written.holds(&target.to_string_lossy()) {
            return Ok(Placement::At(free_name(folder, &name.to_string_lossy())));
        }
        let choice = match self.for_all {
            Some(choice) => choice,
            None => {
                let (choice, for_all) =
                    (self.hooks.ask)(&name.to_string_lossy()).ok_or(Stop::Cancelled)?;
                if for_all {
                    self.for_all = Some(choice);
                }
                choice
            }
        };
        self.check()?;
        Ok(match choice {
            ConflictChoice::Replace => Placement::Replace(target),
            ConflictChoice::KeepBoth => Placement::At(free_name(folder, &name.to_string_lossy())),
            ConflictChoice::Skip => Placement::Skip,
        })
    }

    /// Puts the new entry at `target` through `put`. What is there moves aside first (in its own
    /// folder, so never across file systems) and goes for good only once `put` succeeded; after a
    /// cancel or failure, what `put` left at `target` goes and the old entry comes back. A move
    /// whose source did not go is complete at the target, so the new entry stays: parts of the
    /// source may be gone already. A put that left something out for its name counts as failed: the
    /// old entry comes back, and the source is still whole. `target` is noted as written once the
    /// new entry stays.
    pub(super) fn replacing(
        &mut self,
        target: &Path,
        put: impl FnOnce(&mut Self) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        let folder = target
            .parent()
            .ok_or_else(|| FilesError::invalid_path("no target folder"))?;
        let name = entry_name(target)?.to_string_lossy();
        let aside = folder.join(format!(".{name}.haex-old-{}", uuid::Uuid::new_v4()));
        std::fs::rename(target, &aside).map_err(|error| io_error(error, target))?;
        let refused = self.refused.len();
        // What `put` writes below `target` counts only when it stays.
        let before = std::mem::take(&mut self.written);
        let put = put(self);
        let below = std::mem::replace(&mut self.written, before);
        let complete = self.refused.len() == refused;
        match put {
            Ok(()) | Err(Stop::SourceStays(_)) if complete => {
                self.written.extend(below);
                self.written.add(&target.to_string_lossy());
                remove(&aside, Removal::Permanent)?;
                put
            }
            put => {
                let _ = remove(target, Removal::Permanent);
                if let Err(error) = std::fs::rename(&aside, target) {
                    log::warn!(
                        "files: {} could not come back from {}: {}",
                        Redacted(&target.to_string_lossy()),
                        Redacted(&aside.to_string_lossy()),
                        error.kind()
                    );
                }
                put
            }
        }
    }

    /// Notes `target` as written once `put` left the new entry there.
    pub(super) fn wrote(&self, target: &Path, put: Result<(), Stop>) -> Result<(), Stop> {
        if matches!(put, Ok(()) | Err(Stop::SourceStays(_))) {
            self.written.add(&target.to_string_lossy());
        }
        put
    }
}
