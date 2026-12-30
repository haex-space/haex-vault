//! The backup of a model file an update replaces: `.<file>.<uuid>.backup` beside it, kept until the
//! vault row of the new file is committed.
//!
//! A crash leaves the backup behind, and the files alone do not say whether the row was committed
//! (the models folder is shared by several vaults, none open at startup). So nothing is decided
//! from a guess: without a model file the backup takes its place again at startup; beside a model
//! file it stays until a vault loads the model and its row names one of the two.

use std::fs;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::error::{HaexError, Result};

const SUFFIX: &str = ".backup";

/// A new backup name for `file`.
pub(super) fn backup_path(file: &Path) -> PathBuf {
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("model.gguf");
    file.with_file_name(format!(".{name}.{}{SUFFIX}", Uuid::new_v4()))
}

/// The file name a backup called `name` was made of, `None` when it is no model backup.
fn backed_up_name(name: &str) -> Option<&str> {
    let (file, id) = name
        .strip_prefix('.')?
        .strip_suffix(SUFFIX)?
        .rsplit_once('.')?;
    (Uuid::parse_str(id).is_ok() && file.to_ascii_lowercase().ends_with(".gguf")).then_some(file)
}

/// The backups of `file` in its folder.
fn backups_of(file: &Path) -> Result<Vec<PathBuf>> {
    let (Some(dir), Some(name)) = (file.parent(), file.file_name().and_then(|n| n.to_str())) else {
        return Ok(Vec::new());
    };
    let mut backups = Vec::new();
    for entry in fs::read_dir(dir).map_err(HaexError::from)? {
        let entry = entry.map_err(HaexError::from)?;
        if entry.file_name().to_str().and_then(backed_up_name) == Some(name) {
            backups.push(entry.path());
        }
    }
    Ok(backups)
}

/// Removes every backup of `file`; returns how many there were.
pub(super) fn remove_backups(file: &Path) -> Result<usize> {
    let backups = backups_of(file)?;
    for backup in &backups {
        fs::remove_file(backup).map_err(HaexError::from)?;
    }
    Ok(backups.len())
}

/// Puts the newest backup back in the place of a model file that is missing from the slug folder
/// `dir`: the process ended between moving the old file aside and publishing the new one. The
/// caller holds the slug's publication lock.
pub(super) fn restore_missing(dir: &Path) -> Result<()> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).map_err(HaexError::from)? {
        let entry = entry.map_err(HaexError::from)?;
        let name = entry.file_name();
        let Some(file) = name.to_str().and_then(backed_up_name) else {
            continue;
        };
        let modified = entry.metadata().and_then(|meta| meta.modified()).ok();
        found.push((modified, dir.join(file), entry.path()));
    }
    found.sort_by_key(|(modified, ..)| std::cmp::Reverse(*modified));
    for (_, file, backup) in found {
        if !file.try_exists().map_err(HaexError::from)? {
            fs::rename(&backup, &file).map_err(HaexError::from)?;
        }
    }
    Ok(())
}

/// Decides between the model `file` and its backups by the hash a vault's row expects, before the
/// file is checked: a file with that hash makes the backups dead weight; else a backup with that
/// hash takes its place, and the other file becomes a backup. Does nothing while a download or
/// import of the model holds its publication lock.
#[cfg(any(feature = "llm-llamacpp", test))]
pub(crate) fn settle(models_root: &Path, file: &Path, expected_sha256: &str) -> Result<()> {
    use super::hash::sha256_file;

    let Some(slug) = file.parent().and_then(Path::file_name) else {
        return Ok(());
    };
    let Some(_publication_lock) = super::import::try_publication_lock(models_root, slug)? else {
        return Ok(());
    };
    let backups = backups_of(file)?;
    if backups.is_empty() {
        return Ok(());
    }
    let hash = |path: &Path| {
        sha256_file(path).map_err(|e| HaexError::Io {
            reason: format!("hash {}: {e}", path.display()),
        })
    };
    if hash(file)? == expected_sha256 {
        remove_backups(file)?;
        return Ok(());
    }
    for backup in backups {
        if hash(&backup)? == expected_sha256 {
            let aside = backup_path(file);
            fs::rename(file, &aside).map_err(HaexError::from)?;
            if let Err(error) = fs::rename(&backup, file) {
                // Never leave the model without a file: put the one just set aside back.
                fs::rename(&aside, file).map_err(HaexError::from)?;
                return Err(HaexError::from(error));
            }
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
