//! Local file import: copy an operator-picked GGUF into
//! `<AppLocalData>/models/<slug>/`.
//!
//! Plan §"Datenmodell": "Wird eine eigene GGUF importiert, wird sie
//! kopiert, nicht referenziert." Referencing the original path would
//! break when the user moves or deletes the source, and would tie the
//! model into a location outside the app's sandbox on mobile.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use crate::error::{HaexError, Result};
use crate::files::picked::{self, Opener, PickedFile};

/// Copies the chosen file into `destination`, returning the actual byte count copied. Publishes
/// only a completed copy (a `.tmp` beside it, renamed at the end), preserving an existing model on
/// failure. The destination directory is expected to exist (callers use [`super::paths::slug_dir`]
/// first). A chosen file is a path on a desktop and a provider address on Android (spec 043).
pub async fn copy_into_managed(
    opener: impl Opener + Send + 'static,
    source: PickedFile,
    destination: PathBuf,
) -> Result<u64> {
    let target = destination.clone();
    let copied =
        tauri::async_runtime::spawn_blocking(move || picked::copy_into(&opener, &source, &target))
            .await
            .map_err(|e| HaexError::ModelImport {
                reason: format!("import task: {e}"),
            })?;
    copied.map_err(|e| match e {
        HaexError::NotEnoughSpace | HaexError::Unreadable => e,
        other => HaexError::ModelImport {
            reason: format!("import -> {}: {other}", destination.display()),
        },
    })
}

/// Removes model-import staging files left behind by cancellation or a
/// process crash. Only direct children of managed model slug directories are
/// considered, so unrelated files elsewhere under the app data directory
/// are never touched. A slug whose publication lock (`.locks/<slug>.lock`) another app process
/// holds is skipped: its staging and backup files belong to a download or import still running
/// there (#1336 CHAT-2). The lock is held while the slug's files are removed.
pub fn cleanup_staging_in_dir(models_root: &Path) -> Result<usize> {
    if !models_root.exists() {
        return Ok(0);
    }

    let mut removed = 0usize;
    for slug_entry in fs::read_dir(models_root).map_err(HaexError::from)? {
        let slug_entry = slug_entry.map_err(HaexError::from)?;
        if !slug_entry.file_type().map_err(HaexError::from)?.is_dir() {
            continue;
        }
        // Skips `.locks/` (spec 013 T071): the publication lock files living there are never
        // staging leftovers.
        if slug_entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with('.'))
        {
            continue;
        }
        let Some(_publication_lock) = try_publication_lock(models_root, &slug_entry.file_name())?
        else {
            continue;
        };
        for entry in fs::read_dir(slug_entry.path()).map_err(HaexError::from)? {
            let entry = entry.map_err(HaexError::from)?;
            if !entry.file_type().map_err(HaexError::from)?.is_file() {
                continue;
            }
            let Some(filename) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if filename.ends_with(".tmp")
                || filename.ends_with(".staging")
                || filename.ends_with(".staging.part")
            {
                fs::remove_file(entry.path()).map_err(HaexError::from)?;
                removed += 1;
            }
        }
        // A backup is never removed here: see `super::backup`.
        super::backup::restore_missing(&slug_entry.path())?;
    }
    Ok(removed)
}

/// Takes the slug's cross-process publication lock without waiting (the file
/// [`super::paths::acquire_model_publication_lock`] locks), or `None` when another process holds
/// it. Creates the lock file when missing, so a process starting a download meanwhile waits for
/// this cleanup instead of losing its first staging file to it.
pub(super) fn try_publication_lock(
    models_root: &Path,
    slug: &std::ffi::OsStr,
) -> Result<Option<File>> {
    let locks_dir = models_root.join(super::paths::MODEL_LOCKS_DIRECTORY);
    fs::create_dir_all(&locks_dir).map_err(HaexError::from)?;
    let mut lock_name = slug.to_os_string();
    lock_name.push(".lock");
    // Read and write: Windows refuses a lock on an append-only handle (as in `paths.rs`).
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(locks_dir.join(lock_name))
        .map_err(HaexError::from)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(HaexError::from(e)),
    }
}
