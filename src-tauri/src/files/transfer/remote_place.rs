//! Where an item of a transfer goes, and the question about a name that is taken there (spec 044
//! FR-021).

use std::path::PathBuf;

use super::{soon, Run, Stop};
use crate::files::storage_source::{folder_prefix, path_of, StorageFiles};
use crate::files::transfer::local::free_name;
use crate::files::transfer::remote_plan::Side;
use crate::files::transfer::ConflictChoice;
use crate::files::FilesErrorCode;

/// The place of an item at the target.
pub(super) enum Place {
    Device {
        path: PathBuf,
        /// Whether an entry of that name goes; otherwise the name was free.
        replace: bool,
    },
    Key(String),
    /// The names below the target folder in an encrypted folder.
    Encrypted(Vec<String>),
}

impl Run<'_, '_> {
    pub(super) fn target_storage(&self) -> Option<&StorageFiles> {
        match &self.job.to {
            Side::Storage(files) => Some(files),
            Side::Device => None,
        }
    }

    pub(super) fn place_of(&self, rel: &[String], folder: bool) -> Result<Place, Stop> {
        if self.target.is_some() {
            return Ok(Place::Encrypted(rel.to_vec()));
        }
        Ok(match &self.job.to {
            Side::Device => {
                let mut path = PathBuf::from(&self.job.target);
                path.extend(rel);
                Place::Device {
                    path,
                    replace: false,
                }
            }
            Side::Storage(_) => {
                let mut key = folder_prefix(&self.job.target)?;
                key.push_str(&rel.join("/"));
                if folder {
                    key.push('/');
                }
                Place::Key(key)
            }
        })
    }

    pub(super) fn taken(&self, place: &Place) -> Result<bool, Stop> {
        match place {
            Place::Device { path, .. } => Ok(std::fs::symlink_metadata(path).is_ok()),
            Place::Encrypted(rel) => self.encrypted_taken(rel),
            Place::Key(key) => {
                let files = self.target_storage().expect("a key is on a storage");
                // The name of an encrypted folder is taken too (spec 048).
                if self.handle.block_on(files.named_encrypted(&path_of(key)))? {
                    return Ok(true);
                }
                // A name that differs only in case is taken too (spec 050 research R9).
                if files.access().location.is_tree() {
                    return self.retried(|| self.handle.block_on(files.key_taken(key, None)));
                }
                match self.retried(|| {
                    self.handle
                        .block_on(files.store().head(files.access(), key, soon()))
                }) {
                    Ok(_) => Ok(true),
                    Err(Stop::Failed(error)) if error.code == FilesErrorCode::NotFound => Ok(false),
                    Err(stop) => Err(stop),
                }
            }
        }
    }

    /// The answer to the question about `name`, or the one given for all.
    pub(super) fn choose(&mut self, name: &str) -> Result<ConflictChoice, Stop> {
        let choice = match self.for_all {
            Some(choice) => choice,
            None => {
                let (choice, for_all) = (self.hooks.ask)(name).ok_or(Stop::Cancelled)?;
                if for_all {
                    self.for_all = Some(choice);
                }
                choice
            }
        };
        self.check()?;
        Ok(choice)
    }

    /// Where a file goes, after asking when its name is taken; `None` to skip it.
    pub(super) fn resolve(&mut self, rel: &[String]) -> Result<Option<Place>, Stop> {
        let place = self.place_of(rel, false)?;
        // Only an object storage is not asked; a tree may take another case as the name (R9).
        let objects = self
            .target_storage()
            .is_some_and(|f| !f.access().location.is_tree());
        if self.job.known_free && objects && matches!(place, Place::Key(_)) {
            return Ok(Some(place));
        }
        if !self.taken(&place)? {
            return Ok(Some(place));
        }
        let name = rel.last().cloned().unwrap_or_default();
        let choice = self.choose_for(&name, &place)?;
        Ok(match choice {
            ConflictChoice::Replace => Some(match place {
                Place::Device { path, .. } => Place::Device {
                    path,
                    replace: true,
                },
                place => place,
            }),
            ConflictChoice::Skip => None,
            ConflictChoice::KeepBoth => Some(match place {
                Place::Device { path, .. } => Place::Device {
                    path: free_name(path.parent().unwrap_or(&path), &name),
                    replace: false,
                },
                Place::Key(key) => Place::Key(self.free_key(&key)?),
                Place::Encrypted(rel) => Place::Encrypted(self.encrypted_free(rel)?),
            }),
        })
    }

    /// [`Self::choose`], but both stay when `place` is taken by another spelling of what this
    /// transfer wrote. An object storage and an encrypted folder tell every spelling apart.
    pub(super) fn choose_for(&mut self, name: &str, place: &Place) -> Result<ConflictChoice, Stop> {
        let written = match place {
            Place::Device { path, .. } => self.written.holds(&path.to_string_lossy()),
            Place::Key(key) => {
                let tree = |f: &StorageFiles| f.access().location.is_tree();
                self.target_storage().is_some_and(tree) && self.written.holds(key)
            }
            Place::Encrypted(_) => false,
        };
        if written {
            return Ok(ConflictChoice::KeepBoth);
        }
        self.choose(name)
    }

    /// The first free `<stem> (n)<ext>` beside `key`.
    pub(super) fn free_key(&self, key: &str) -> Result<String, Stop> {
        let (folder, name) = key.rsplit_once('/').map_or(("", key), |(f, n)| (f, n));
        let (stem, ext) = match name.rfind('.') {
            Some(dot) if dot > 0 => name.split_at(dot),
            _ => (name, ""),
        };
        for n in 2.. {
            let candidate = if folder.is_empty() {
                format!("{stem} ({n}){ext}")
            } else {
                format!("{folder}/{stem} ({n}){ext}")
            };
            if !self.taken(&Place::Key(candidate.clone()))? {
                return Ok(candidate);
            }
        }
        unreachable!("some number is free")
    }
}
