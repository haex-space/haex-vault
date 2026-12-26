//! The folder half of a deletion (spec 112 R4, SC-006). A folder is renamed to `<name>.deleting` first
//! (atomic on one volume), the rows go, and only then the renamed folder is removed. If the rows cannot
//! go, the folder is renamed back, so a kind is never half deleted. A start that finds a `.deleting`
//! folder (the app ended in between) finishes the removal or restores the folder: [`recover`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::report::LocalDataLeft;

const SUFFIX: &str = ".deleting";

/// The name a folder has while it is being deleted.
pub fn hidden_name(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(SUFFIX);
    PathBuf::from(name)
}

fn left(path: &Path, error: &io::Error) -> LocalDataLeft {
    LocalDataLeft {
        what: path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ),
        why: error.to_string(),
    }
}

/// A folder moved aside, and where it was.
#[derive(Debug)]
pub struct Hidden {
    pub original: PathBuf,
    pub hidden: PathBuf,
}

/// Renames every existing folder of `paths` aside. When one cannot be renamed (on Windows a folder with
/// an open file) the ones already moved are moved back and the reason is returned: nothing changed.
pub fn hide(paths: &[PathBuf]) -> Result<Vec<Hidden>, LocalDataLeft> {
    let mut done: Vec<Hidden> = Vec::new();
    for path in paths {
        let hidden = hidden_name(path);
        match fs::symlink_metadata(path) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                match fs::symlink_metadata(&hidden) {
                    Ok(_) => done.push(Hidden {
                        original: path.clone(),
                        hidden,
                    }),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => {
                        restore(&done);
                        return Err(left(&hidden, &error));
                    }
                }
                continue;
            }
            Err(error) => {
                restore(&done);
                return Err(left(path, &error));
            }
        }
        // A leftover of an earlier deletion is removed first, so the rename has a free name.
        if let Err(error) = remove_any(&hidden) {
            restore(&done);
            return Err(left(&hidden, &error));
        }
        if let Err(error) = fs::rename(path, &hidden) {
            restore(&done);
            return Err(left(path, &error));
        }
        done.push(Hidden {
            original: path.clone(),
            hidden,
        });
    }
    Ok(done)
}

/// Moves the folders back; used when the rows could not be deleted.
pub fn restore(hidden: &[Hidden]) -> Vec<LocalDataLeft> {
    hidden
        .iter()
        .filter_map(|item| {
            fs::rename(&item.hidden, &item.original)
                .err()
                .map(|error| left(&item.hidden, &error))
        })
        .collect()
}

/// Removes the renamed folders. What cannot be removed stays as `<name>.deleting` and is reported;
/// the next start finishes it.
pub fn remove(hidden: &[Hidden]) -> Vec<LocalDataLeft> {
    hidden
        .iter()
        .filter_map(|item| {
            remove_any(&item.hidden)
                .err()
                .map(|error| left(&item.hidden, &error))
        })
        .collect()
}

fn remove_any(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// What start-up found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recovery {
    pub removed: Vec<PathBuf>,
    pub restored: Vec<PathBuf>,
    pub failed: Vec<LocalDataLeft>,
}

/// Finishes or undoes an interrupted deletion of the folders `paths` of one kind. `has_rows` says
/// whether the kind's tables still hold rows: then the deletion did not commit and the folder is
/// restored; otherwise it is removed. A kind without tables never has rows, so its deletion is finished.
pub fn recover(paths: &[PathBuf], has_rows: bool) -> Recovery {
    let mut out = Recovery::default();
    for path in paths {
        let hidden = hidden_name(path);
        if has_rows {
            if fs::symlink_metadata(&hidden).is_err() {
                continue;
            }
            if fs::symlink_metadata(path).is_ok() {
                // Both exist: the kind wrote again after the restore began. Keep the hidden one for a
                // person to look at rather than overwrite live data.
                out.failed.push(left(
                    &hidden,
                    &io::Error::other("the folder exists again; the old one was kept aside"),
                ));
                continue;
            }
            match fs::rename(&hidden, path) {
                Ok(()) => out.restored.push(path.clone()),
                Err(error) => out.failed.push(left(&hidden, &error)),
            }
        } else {
            // A staged folder is durable evidence that the whole kind's deletion had started. Finish
            // every folder of that kind, including ones not yet renamed when the app stopped.
            // A live folder beside its renamed one was made after the deletion (a model
            // downloaded again), so only the leftover goes.
            let candidate = if fs::symlink_metadata(&hidden).is_ok() {
                &hidden
            } else {
                path
            };
            if fs::symlink_metadata(candidate).is_err() {
                continue;
            }
            match remove_any(candidate) {
                Ok(()) => out.removed.push(candidate.clone()),
                Err(error) => out.failed.push(left(candidate, &error)),
            }
        }
    }
    out
}
