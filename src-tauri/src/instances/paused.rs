//! A vault a link filled only in part, whose link is paused (spec 106, user story 3, FR-015,
//! research R11).
//!
//! From the host's plan on (the record a break is continued from is stored then), the vault
//! carries a `vault.db.paused` marker instead of the `.pending` one, whether the link runs, waits
//! for the main device or the app is gone. The startup cleanup keeps a `.paused` vault for the retention time and
//! takes back one older, so a standby that ended with the app closed (iOS gives a program no time
//! in the background; Android may end it) does not lose a transfer. The marker's modification time
//! is the start of the transfer, so the 24 hours count from there and a vault paused late does not
//! live longer than one paused early. The marker is empty and holds no key.
//!
//! A vault with this marker is not an instance: it is not listed and cannot be opened until the
//! link has finished.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::paths::{get_pending_marker_path, validate_instance_name};
use super::vault_paths::DATABASE_FILE;
use crate::sync::link::pending::MAX_AGE_MS;

pub const PAUSED_MARKER_EXTENSION: &str = "db.paused";

/// A vault whose link is paused, as the start page lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PausedVault {
    pub name: String,
    /// Milliseconds since the epoch when it can no longer be continued.
    pub expires_at: u64,
}

/// The `vault.db.paused` marker beside the database `db_path`.
pub fn get_paused_marker_path(db_path: &Path) -> PathBuf {
    let mut path = db_path.to_path_buf();
    path.set_extension(PAUSED_MARKER_EXTENSION);
    path
}

/// Marks the vault paused: the `.paused` marker comes first and carries the start of the transfer
/// as its modification time, then the `.pending` marker goes. A crash between the two leaves both,
/// and the startup treats the vault as paused; the other order would leave a half-filled vault
/// with neither marker.
pub fn mark_paused(db_path: &Path, started_at_ms: i64) -> io::Result<()> {
    let marker = get_paused_marker_path(db_path);
    let file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&marker)?;
    let started = UNIX_EPOCH + Duration::from_millis(u64::try_from(started_at_ms).unwrap_or(0));
    file.set_modified(started)?;
    drop(file);
    match fs::remove_file(get_pending_marker_path(db_path)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Removes the `.paused` marker: the link finished, or the vault goes.
pub fn clear(db_path: &Path) -> io::Result<()> {
    match fs::remove_file(get_paused_marker_path(db_path)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Whether the vault at `db_path` carries the `.paused` marker.
pub fn is_paused(db_path: &Path) -> bool {
    get_paused_marker_path(db_path).exists()
}

/// When the paused vault at `db_path` can no longer be continued, milliseconds since the epoch;
/// `None` without a marker.
pub fn expires_at(db_path: &Path) -> Option<u64> {
    let started = fs::metadata(get_paused_marker_path(db_path))
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?;
    Some(
        u64::try_from(started.as_millis())
            .ok()?
            .saturating_add(MAX_AGE_MS as u64),
    )
}

/// Whether the paused vault at `db_path` is past its retention time at `now`. A marker whose time
/// cannot be read counts as expired: nothing is kept that cannot be told how long it may stay.
pub fn is_expired(db_path: &Path, now: SystemTime) -> bool {
    let now_ms = now
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0);
    expires_at(db_path).is_none_or(|end| now_ms >= end)
}

/// The vaults under `vaults_dir` whose link is paused and may still be continued at `now`, by
/// name. A missing folder has none.
pub fn list_paused(vaults_dir: &Path, now: SystemTime) -> Vec<PausedVault> {
    let Ok(entries) = fs::read_dir(vaults_dir) else {
        return Vec::new();
    };
    let mut found: Vec<PausedVault> = entries
        .flatten()
        .filter_map(|entry| {
            let folder = entry.path();
            let name = folder.file_name()?.to_str()?.to_string();
            if name.starts_with('.') || validate_instance_name(&name).is_err() {
                return None;
            }
            let database = folder.join(DATABASE_FILE);
            if !database.is_file() || !is_paused(&database) || is_expired(&database, now) {
                return None;
            }
            Some(PausedVault {
                name,
                expires_at: expires_at(&database)?,
            })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

#[cfg(test)]
#[path = "paused_tests.rs"]
mod tests;
