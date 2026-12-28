//! The single entries a transfer on this device works with (spec 044 FR-018 to FR-024): their
//! names, removing one (into the trash on desktops, FR-023), links as links, and a free name for
//! "keep both"; and what a transfer wrote, so that it never replaces that.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::local::Removal;
use crate::files::local::ops::io_error;
use crate::files::{FilesError, FilesErrorCode};
use crate::locks::lock_or_recover;
use crate::remote_storage::fold_name;

/// The paths a transfer wrote. A target that ignores case or normalisation reports
/// another spelling of one ([`fold_name`]) as taken, and replacing it would lose what was just
/// written. The very spelling that was written is not held: a retry asks about it as about any
/// other. Clones share the paths, so a retry knows them too.
#[derive(Debug, Clone, Default)]
pub(crate) struct Written(Arc<Mutex<Paths>>);

#[derive(Debug, Default)]
struct Paths {
    /// Written entries and the folders above them, as spelled.
    spelled: HashSet<PathBuf>,
    /// Written entries, folded; all below them is written too.
    made: HashSet<PathBuf>,
    /// The folders above them, folded.
    above: HashSet<PathBuf>,
}

fn folded(path: &Path) -> PathBuf {
    PathBuf::from(fold_name(&path.to_string_lossy()))
}

impl Written {
    pub(crate) fn add(&self, path: &str) {
        let path = Path::new(path);
        let fold = folded(path);
        let mut paths = lock_or_recover(&self.0);
        paths
            .spelled
            .extend(path.ancestors().map(Path::to_path_buf));
        paths
            .above
            .extend(fold.ancestors().skip(1).map(Path::to_path_buf));
        paths.made.insert(fold);
    }

    /// Takes over what `other` holds.
    pub(super) fn extend(&self, other: Self) {
        let other = std::mem::take(&mut *lock_or_recover(&other.0));
        let mut paths = lock_or_recover(&self.0);
        paths.spelled.extend(other.spelled);
        paths.made.extend(other.made);
        paths.above.extend(other.above);
    }

    /// Whether `path` is another spelling of an entry that was written, lies in one, or holds one.
    pub(crate) fn holds(&self, path: &str) -> bool {
        let path = Path::new(path);
        let paths = lock_or_recover(&self.0);
        let other = |at: &Path| !paths.spelled.contains(at);
        (other(path) && paths.above.contains(&folded(path)))
            || path
                .ancestors()
                .any(|at| other(at) && paths.made.contains(&folded(at)))
    }
}

/// The last part of `path`.
pub(super) fn entry_name(path: &Path) -> Result<&OsStr, FilesError> {
    path.file_name()
        .ok_or_else(|| FilesError::invalid_path("path must name an entry"))
}

/// Removes an entry (a link itself, never its target).
pub(crate) fn remove(path: &Path, how: Removal) -> Result<(), FilesError> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Ok(());
    };
    if how == Removal::Trash {
        return trash(path);
    }
    let removed = if meta.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    removed.map_err(|error| io_error(error, path))
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn trash(path: &Path) -> Result<(), FilesError> {
    trash::delete(path).map_err(|error| {
        // `trash::Error` prints its `Debug`, which holds the paths it names; the log keeps only the
        // variant. The path can come from an encrypted folder (spec 048 FR-027).
        let debug = format!("{error:?}");
        let variant = debug
            .split(|c: char| !c.is_alphanumeric())
            .next()
            .unwrap_or("unknown");
        log::warn!(
            "files: moving {} to the trash failed: {variant}",
            crate::files::encrypted::redacted::Redacted(&path.to_string_lossy())
        );
        FilesError::new(
            FilesErrorCode::NoAccess,
            "the system's trash refused the entry",
        )
    })
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn trash(_path: &Path) -> Result<(), FilesError> {
    Err(FilesError::new(
        FilesErrorCode::Unsupported,
        "no trash on this platform",
    ))
}

#[cfg(unix)]
pub(super) fn copy_link(source: &Path, target: &Path) -> Result<(), FilesError> {
    let points = std::fs::read_link(source).map_err(|error| io_error(error, source))?;
    std::os::unix::fs::symlink(points, target).map_err(|error| write_error(error, target))
}

/// Windows needs other rights for links; the target of a file link is copied as a file.
#[cfg(not(unix))]
pub(super) fn copy_link(source: &Path, target: &Path) -> Result<(), FilesError> {
    if source.is_file() {
        std::fs::copy(source, target)
            .map(|_| ())
            .map_err(|error| write_error(error, target))
    } else {
        Ok(())
    }
}

/// An I/O failure while writing, with a full disk named as such.
pub(super) fn write_error(error: std::io::Error, path: &Path) -> FilesError {
    if error.kind() == ErrorKind::StorageFull {
        return FilesError::new(FilesErrorCode::NoSpace, "the target is full");
    }
    io_error(error, path)
}

/// Moves the finished `part` to `target` in the same folder. An entry that took the name meanwhile
/// stays, and the answer is `AlreadyExists`.
pub(crate) fn place_new(
    part: &Path,
    target: &Path,
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    match std::fs::hard_link(part, target) {
        Ok(()) => {
            let _ = std::fs::remove_file(part);
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Err(error),
        Err(_) => place_without_links(part, target, rename),
    }
}

/// [`place_new`] where there are no hard links (FAT, the shared storage of Android): an empty file
/// takes the name, which only works when it is free, and the part replaces that one.
fn place_without_links(
    part: &Path,
    target: &Path,
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    drop(File::create_new(target)?);
    rename(part, target).inspect_err(|_| {
        let _ = std::fs::remove_file(target);
    })
}

/// Makes the names in `folder` safe on the disk, so a power loss does not take one that a row counts as
/// there. Windows cannot do it for a folder, and some file systems refuse it: then the name is as safe
/// as they make it.
pub(super) fn sync_folder(folder: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // What took the folder's place meanwhile, like a FIFO, is refused instead of waited for.
        let opened = std::fs::File::options()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NONBLOCK)
            .open(folder);
        if let Err(error) = opened.and_then(|folder| folder.sync_all()) {
            log::debug!("files: a folder could not be synced: {error}");
        }
    }
    #[cfg(not(unix))]
    let _ = folder;
}

/// The first name `<stem> (n)<ext>` that is free in `folder`, counting from 2.
pub fn free_name(folder: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    (2..)
        .map(|n| folder.join(format!("{stem} ({n}){ext}")))
        .find(|path| std::fs::symlink_metadata(path).is_err())
        .expect("some number is free")
}

#[cfg(test)]
#[path = "entries_tests.rs"]
mod tests;
