//! Creating folders and renaming entries on this device (spec 044 FR-017, FR-037). Paths come in
//! resolved: a folder through [`crate::files::local::resolve`], an entry through
//! [`crate::files::local::resolve_entry`], so a link is renamed itself, not its target. Nothing in
//! haex-vault's own places changes, whoever asks.

use std::path::Path;

use crate::files::local::ops::{io_error, stat};
use crate::files::local::OwnPlaces;
use crate::files::{Entry, FilesError, FilesErrorCode};

/// The longest name most file systems take, in bytes.
const MAX_NAME: usize = 255;

/// Characters Windows refuses in a name; refused everywhere, as a folder made here may later be
/// copied to a Windows drive or a storage.
pub(crate) const FORBIDDEN: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\0'];

/// Whether `name` may name an entry haex-vault writes: the one rule for every system, whichever
/// one runs.
pub fn check_name(name: &str) -> Result<(), FilesError> {
    check_stored_name(name)?;
    if is_device_name(name) {
        return Err(FilesError::new(
            FilesErrorCode::InvalidName,
            "Windows keeps this name for a device",
        ));
    }
    Ok(())
}

/// [`check_name`] without the device names: the rule an entry stored before they were refused
/// satisfies, so it stays readable, renamable and deletable.
pub(crate) fn check_stored_name(name: &str) -> Result<(), FilesError> {
    let invalid = |message: &str| Err(FilesError::new(FilesErrorCode::InvalidName, message));
    if name.trim().is_empty() || name == "." || name == ".." {
        return invalid("the name is empty");
    }
    if name.len() > MAX_NAME {
        return invalid("the name is too long");
    }
    if name.contains(FORBIDDEN) || name.chars().any(char::is_control) {
        return invalid("the name holds a character that is not allowed");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return invalid("the name must not end with a dot or a space");
    }
    Ok(())
}

/// [`check_name`] for a file that is copied or moved: the reason names the way out.
pub(crate) fn check_copied_name(name: &str) -> Result<(), FilesError> {
    check_name(name).map_err(|error| {
        let reason = format!(
            "the name does not work on every system ({}); rename it first",
            error.message
        );
        FilesError::new(error.code, reason)
    })
}

/// [`check_copied_name`] for what writing the relative `path` (`/` between names) creates: its
/// last name, and every folder above it that `exists` does not know.
pub(crate) fn check_new_path(path: &str, exists: impl Fn(&str) -> bool) -> Result<(), FilesError> {
    let name_of = |path: &str| path.rsplit('/').next().unwrap_or_default().to_owned();
    for (end, _) in path.match_indices('/') {
        let folder = &path[..end];
        if !exists(folder) {
            check_copied_name(&name_of(folder))?;
        }
    }
    check_copied_name(&name_of(path))
}

/// Whether `part` can be one name of a path at all, portable or not.
pub(crate) fn is_path_part(part: &str) -> bool {
    !(part.is_empty() || part == "." || part == ".." || part.contains(['/', '\0']))
}

/// Whether a `/`-separated `path` climbs to a parent folder anywhere.
pub(crate) fn has_parent_part(path: &str) -> bool {
    path.split('/').any(|part| part == "..")
}

/// Whether Windows takes `name` for a device (`CON`, `NUL.txt`, `COM1`, ...).
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
        })
}

/// The longest ending that stays when [`portable_name`] cuts a name; a longer one is no ending.
const MAX_ENDING_BYTES: usize = 20;

/// `name` made to pass [`check_name`]: every character a system refuses becomes `with` (empty
/// drops it), no space or dot stays at the end, a device name gets a `_` in front, and the stem is
/// cut to `max_bytes` (at most [`MAX_NAME`]) and `max_chars`, the ending staying. Empty when
/// nothing is left or fits.
pub(crate) fn portable_name(name: &str, with: &str, max_bytes: usize, max_chars: usize) -> String {
    let mut cleaned = String::with_capacity(name.len());
    for c in name.chars() {
        if FORBIDDEN.contains(&c) || c.is_control() {
            cleaned.push_str(with);
        } else {
            cleaned.push(c);
        }
    }
    let end = |c: char| c == '.' || c.is_whitespace();
    let mut cleaned = cleaned.trim_end_matches(end).to_owned();
    if is_device_name(&cleaned) {
        cleaned.insert(0, '_');
    }
    let max_bytes = max_bytes.min(MAX_NAME);
    let cut = cut_name(&cleaned, max_bytes, max_chars);
    // Cutting can leave a device name.
    if is_device_name(&cut) {
        return cut_name(&format!("_{cut}"), max_bytes, max_chars);
    }
    cut
}

/// `cleaned` with its stem cut to the limits; an ending that leaves no room for a stem goes.
fn cut_name(cleaned: &str, max_bytes: usize, max_chars: usize) -> String {
    let end = |c: char| c == '.' || c.is_whitespace();
    if cleaned.len() <= max_bytes && cleaned.chars().count() <= max_chars {
        return cleaned.to_owned();
    }
    let ending = cleaned
        .rfind('.')
        .filter(|dot| *dot > 0 && cleaned.len() - dot <= MAX_ENDING_BYTES + 1)
        .map(|dot| &cleaned[dot..])
        .filter(|ending| ending.len() < max_bytes && ending.chars().count() < max_chars)
        .unwrap_or_default();
    let room_bytes = max_bytes.saturating_sub(ending.len());
    let room_chars = max_chars.saturating_sub(ending.chars().count());
    let stem: String = cleaned[..cleaned.len() - ending.len()]
        .char_indices()
        .take(room_chars)
        .take_while(|(at, c)| at + c.len_utf8() <= room_bytes)
        .map(|(_, c)| c)
        .collect();
    let stem = stem.trim_end_matches(end);
    if stem.is_empty() && ending.is_empty() {
        return String::new();
    }
    let stem = if stem.is_empty() { "_" } else { stem };
    format!("{stem}{ending}")
}

/// Refuses `path` when it is in haex-vault's own places or holds one (a folder that holds haex-vault's data
/// does not move away under it).
fn refuse_own(path: &Path, own: &OwnPlaces) -> Result<(), FilesError> {
    if own.touches(path, true) {
        return Err(FilesError::new(
            FilesErrorCode::HaexOwned,
            "HaexVault's own data is read-only",
        ));
    }
    Ok(())
}

fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Creates the folder `name` in `parent`.
pub fn create_folder(parent: &Path, name: &str, own: &OwnPlaces) -> Result<Entry, FilesError> {
    check_name(name)?;
    let target = parent.join(name);
    refuse_own(&target, own)?;
    if exists(&target) {
        return Err(FilesError::new(FilesErrorCode::Exists, "the name is taken"));
    }
    std::fs::create_dir(&target).map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => {
            FilesError::new(FilesErrorCode::Exists, "the name is taken")
        }
        _ => io_error(error, &target),
    })?;
    stat(&target, own)
}

/// Creates the empty file `name` in `parent`; a name that is taken is refused.
pub fn create_file(parent: &Path, name: &str, own: &OwnPlaces) -> Result<Entry, FilesError> {
    check_name(name)?;
    let target = parent.join(name);
    refuse_own(&target, own)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => {
                FilesError::new(FilesErrorCode::Exists, "the name is taken")
            }
            _ => io_error(error, &target),
        })?;
    stat(&target, own)
}

/// Renames the entry `path` to `new_name` in the same folder. A name that is taken is refused,
/// unless it is the entry itself (a change of case on a file system that ignores case).
pub fn rename(path: &Path, new_name: &str, own: &OwnPlaces) -> Result<Entry, FilesError> {
    check_name(new_name)?;
    let parent = path
        .parent()
        .ok_or_else(|| FilesError::invalid_path("path must name an entry"))?;
    let target = parent.join(new_name);
    refuse_own(path, own)?;
    refuse_own(&target, own)?;
    if target == path {
        return stat(path, own);
    }
    if exists(&target) && !same_entry(path, &target) {
        return Err(FilesError::new(FilesErrorCode::Exists, "the name is taken"));
    }
    std::fs::rename(path, &target).map_err(|error| io_error(error, path))?;
    stat(&target, own)
}

/// Whether two spellings name the same entry (case-insensitive file systems).
pub(crate) fn same_entry(a: &Path, b: &Path) -> bool {
    match (std::fs::symlink_metadata(a), std::fs::symlink_metadata(b)) {
        #[cfg(unix)]
        (Ok(a), Ok(b)) => {
            use std::os::unix::fs::MetadataExt;
            a.dev() == b.dev() && a.ino() == b.ino()
        }
        #[cfg(not(unix))]
        (Ok(_), Ok(_)) => a
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy()),
        _ => false,
    }
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
