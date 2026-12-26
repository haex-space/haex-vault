//! A folder of this device as a place (research R1, R10): the file system without following links,
//! the system's trash on desktops and the rule trash elsewhere. Every call runs on a blocking
//! thread.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use async_trait::async_trait;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use super::place::{split, trash_path, unreachable, Facts, Listing, Place, SkipReason, Trashed};
use crate::files::local::edit::{check_new_path, is_path_part, same_entry};
use crate::files::local::ops::io_error;
use crate::files::transfer::local::CHUNK;
use crate::files::transfer::remote::Side;
use crate::files::{FilesError, FilesErrorCode};

/// A folder of this device; `root` is absolute.
#[derive(Debug, Clone)]
pub struct DevicePlace {
    root: PathBuf,
    /// Mirrored deletions go to the system's trash (desktops); otherwise to the rule trash.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    system_trash: bool,
}

impl DevicePlace {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            system_trash: cfg!(not(any(target_os = "android", target_os = "ios"))),
        }
    }

    /// A place that uses the rule trash also on desktops (tests, which must not fill the user's
    /// trash).
    pub fn with_rule_trash(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            system_trash: false,
        }
    }

    fn at(&self, path: &str) -> Result<PathBuf, FilesError> {
        if !path.is_empty() && path.split(['/', '\\']).any(|part| !is_path_part(part)) {
            return Err(FilesError::invalid_path(
                "a device path has a non-normal component",
            ));
        }
        let relative = Path::new(path);
        if relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(FilesError::invalid_path(
                "a device path must be relative to its place",
            ));
        }

        let root =
            std::fs::canonicalize(&self.root).map_err(|error| io_error(error, &self.root))?;
        let candidate = root.join(relative);
        let mut existing = candidate.clone();
        let mut missing = Vec::<OsString>::new();
        loop {
            match std::fs::symlink_metadata(&existing) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    return Err(FilesError::invalid_path(
                        "a device path cannot cross a symbolic link",
                    ));
                }
                Ok(_) => break,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    let Some(name) = existing.file_name() else {
                        return Err(unreachable("the place's folder is missing"));
                    };
                    missing.push(name.to_owned());
                    existing.pop();
                }
                Err(error) => return Err(io_error(error, &existing)),
            }
        }
        let resolved =
            std::fs::canonicalize(&existing).map_err(|error| io_error(error, &existing))?;
        if !resolved.starts_with(&root) {
            return Err(FilesError::invalid_path("a device path leaves its place"));
        }
        let mut safe = resolved;
        for name in missing.iter().rev() {
            safe.push(name);
        }
        Ok(safe)
    }
}

/// Runs `work` on a blocking thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, FilesError> + Send + 'static,
) -> Result<T, FilesError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| FilesError::new(FilesErrorCode::Unsupported, "the work stopped"))?
}

fn facts_of(meta: &std::fs::Metadata) -> Facts {
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or(0);
    Facts {
        size: meta.len(),
        mtime_ms,
        hash: None,
    }
}

/// The relative path of `path` below `root`, `/` between names; `None` when a name is no text.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let names: Option<Vec<&str>> = rest.iter().map(|part| part.to_str()).collect();
    Some(names?.join("/"))
}

/// The root of a place is a folder (the check of [`Place::check_root`]).
fn check_root_dir(root: &Path) -> Result<(), FilesError> {
    match std::fs::metadata(root) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(unreachable("the place is not a folder")),
        Err(_) => Err(unreachable("the place's folder is missing or unreadable")),
    }
}

fn list(root: &Path, cancel: &CancellationToken) -> Result<Listing, FilesError> {
    check_root_dir(root)?;
    std::fs::read_dir(root).map_err(|_| unreachable("the place's folder cannot be read"))?;
    let mut listing = Listing::default();
    for entry in walkdir::WalkDir::new(root).min_depth(1).follow_links(false) {
        if cancel.is_cancelled() {
            return Err(FilesError::new(FilesErrorCode::Unsupported, "cancelled"));
        }
        // A folder that cannot be read would look like its files were deleted, so it fails the
        // listing.
        let entry = entry.map_err(|error| {
            let rel = error
                .path()
                .and_then(|path| relative(root, path))
                .unwrap_or_default();
            FilesError::new(
                FilesErrorCode::NoAccess,
                format!("the folder {rel} of the place cannot be read"),
            )
        })?;
        let Some(rel) = relative(root, entry.path()) else {
            listing.skipped.push((
                entry.path().to_string_lossy().into_owned(),
                SkipReason::BadName,
            ));
            continue;
        };
        let kind = entry.file_type();
        if kind.is_symlink() {
            listing.skipped.push((rel, SkipReason::Link));
        } else if kind.is_dir() {
            listing.folders.insert(rel);
        } else if kind.is_file() {
            match entry.metadata() {
                Ok(meta) => {
                    listing.files.insert(rel, facts_of(&meta));
                }
                Err(_) => listing.skipped.push((rel, SkipReason::NoAccess)),
            }
        }
    }
    Ok(listing)
}

fn hash_file(path: &Path, cancel: &CancellationToken) -> Result<String, FilesError> {
    let mut file = std::fs::File::open(path).map_err(|error| io_error(error, path))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        if cancel.is_cancelled() {
            return Err(FilesError::new(FilesErrorCode::Unsupported, "cancelled"));
        }
        let read = file.read(&mut buf).map_err(|error| io_error(error, path))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Lowercase hex of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Moves `from` to `to`, refusing a name that is taken: a file that appeared after the listing, or
/// one the listing knows by another case on a file system that ignores case. A change of case of
/// the file itself goes through.
fn move_file(from: &Path, to: &Path) -> Result<(), FilesError> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|error| io_error(error, parent))?;
    }
    if std::fs::symlink_metadata(to).is_ok() && !same_entry(from, to) {
        return Err(FilesError::new(FilesErrorCode::Exists, "the name is taken"));
    }
    std::fs::rename(from, to).map_err(|error| io_error(error, from))
}

#[async_trait]
impl Place for DevicePlace {
    async fn list_tree(&self, cancel: &CancellationToken) -> Result<Listing, FilesError> {
        let (root, cancel) = (self.root.clone(), cancel.clone());
        blocking(move || list(&root, &cancel)).await
    }

    async fn check_root(&self) -> Result<(), FilesError> {
        let root = self.root.clone();
        blocking(move || check_root_dir(&root)).await
    }

    async fn stat(&self, path: &str) -> Result<Option<Facts>, FilesError> {
        let place = self.clone();
        let path = path.to_owned();
        blocking(move || {
            let at = place.at(&path)?;
            match std::fs::symlink_metadata(&at) {
                Ok(meta) if meta.is_file() => Ok(Some(facts_of(&meta))),
                Ok(_) => Ok(None),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(io_error(error, &at)),
            }
        })
        .await
    }

    async fn hash(&self, path: &str, cancel: &CancellationToken) -> Result<String, FilesError> {
        let (place, path, cancel) = (self.clone(), path.to_owned(), cancel.clone());
        blocking(move || {
            let at = place.at(&path)?;
            hash_file(&at, &cancel)
        })
        .await
    }

    async fn create_folder(&self, path: &str) -> Result<(), FilesError> {
        let (place, path) = (self.clone(), path.to_owned());
        blocking(move || {
            let at = place.at(&path)?;
            if !at.is_dir() {
                check_new_path(&path, |folder| place.root.join(folder).is_dir())?;
            }
            std::fs::create_dir_all(&at).map_err(|error| io_error(error, &at))
        })
        .await
    }

    async fn rename(&self, from: &str, to: &str) -> Result<(), FilesError> {
        let (place, from, to) = (self.clone(), from.to_owned(), to.to_owned());
        blocking(move || {
            check_new_path(&to, |folder| place.root.join(folder).is_dir())?;
            let (from, to) = (place.at(&from)?, place.at(&to)?);
            move_file(&from, &to)
        })
        .await
    }

    async fn delete(&self, path: &str) -> Result<(), FilesError> {
        let (place, path) = (self.clone(), path.to_owned());
        blocking(move || {
            let at = place.at(&path)?;
            std::fs::remove_file(&at).map_err(|error| io_error(error, &at))
        })
        .await
    }

    async fn trash(&self, path: &str, run: &str) -> Result<Trashed, FilesError> {
        let (place, path, run) = (self.clone(), path.to_owned(), run.to_owned());
        blocking(move || {
            let at = place.at(&path)?;
            let rule = trash_path(&run, &path);
            let target = place.at(&rule)?;
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            if place.system_trash && trash::delete(&at).is_ok() {
                return Ok(Trashed::System);
            }
            move_file(&at, &target)?;
            Ok(Trashed::Rule(rule))
        })
        .await
    }

    async fn read_text(&self, path: &str, max: usize) -> Result<Option<String>, FilesError> {
        let (place, path) = (self.clone(), path.to_owned());
        blocking(move || {
            let at = place.at(&path)?;
            let meta = match std::fs::metadata(&at) {
                Ok(meta) => meta,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(io_error(error, &at)),
            };
            if meta.len() > max as u64 {
                return Err(FilesError::new(
                    FilesErrorCode::TooLarge,
                    "the file is too large",
                ));
            }
            let bytes = std::fs::read(&at).map_err(|error| io_error(error, &at))?;
            String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| FilesError::new(FilesErrorCode::Binary, "the file is no text"))
        })
        .await
    }

    async fn write_text(&self, path: &str, text: &str) -> Result<(), FilesError> {
        let (place, path, text) = (self.clone(), path.to_owned(), text.to_owned());
        blocking(move || {
            let at = place.at(&path)?;
            let (folder, name) = split(&path);
            let part = place
                .at(folder)?
                .join(format!(".{name}.haex-part-{}", uuid::Uuid::new_v4()));
            std::fs::write(&part, text).map_err(|error| io_error(error, &part))?;
            std::fs::rename(&part, &at).map_err(|error| {
                let _ = std::fs::remove_file(&part);
                io_error(error, &at)
            })
        })
        .await
    }

    fn side(&self) -> Side {
        Side::Device
    }

    fn full_path(&self, path: &str) -> String {
        self.root.join(path).to_string_lossy().into_owned()
    }
}

#[cfg(test)]
#[path = "place_device_tests.rs"]
mod tests;
