//! What is left of a copy from another device when the vault closes in the middle of it (spec 125
//! US4, research R8): one row of `haex_files_interrupted_no_sync` per copy, written before its first
//! byte and removed when it is done, cancelled or has failed. A row whose copy does not run is what
//! the window lists with "Fortsetzen" and "Verwerfen".
//!
//! A row belongs to the device that wrote it: in a vault file copied to another device it is neither
//! listed nor cleaned up.

use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

use haex_crdt::rusqlite::{params, types::Type, Row};
use haex_crdt::CrdtTransaction;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::local::CHUNK;
use super::remote_plan::Item;
use super::TransferManager;
use crate::error::Result;
use crate::file_sync::place_device::hex;
use crate::files::local::drives::space;
use crate::files::local::no_follow::{of_file, without_following};
use crate::files::local::ops::io_error;
use crate::files::{FilesError, FilesErrorCode};
use crate::storage::query::Query;
use crate::vault_gate::VaultDb;

/// How long partial data that is not continued stays (FR-016).
pub const MAX_AGE_MS: i64 = 30 * 24 * 60 * 60 * 1000;

const COLUMNS: &str = "id, source_id, target, items, items_done, place, part, mark_etag, \
                       checkpoint, finalizing_path, final_size, final_sha256, part_sha256";

/// A copy as its row holds it.
#[derive(Debug, Clone)]
pub struct Interrupted {
    /// The transfer's id.
    pub id: String,
    /// `peer:<device>` or `share:<id>`.
    pub source_id: String,
    /// The folder of this device it copies into.
    pub target: String,
    pub(super) items: Vec<Item>,
    pub(super) state: State,
}

/// How far a copy is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct State {
    /// How many of the items are finished.
    pub(super) items_done: usize,
    /// The file after them, once it was begun.
    pub(super) current: Option<Current>,
}

/// The file a copy is at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Current {
    /// Its final path, after an answered name conflict.
    pub(super) place: PathBuf,
    pub(super) part: PathBuf,
    /// The version its bytes are of; `None` while the source cannot name one.
    pub(super) etag: Option<String>,
    /// How many bytes of `part` are safely on the disk.
    pub(super) checkpoint: u64,
    /// The hash of these bytes: the part file lies in an ordinary folder, where others can write it.
    pub(super) part_sha256: Option<String>,
    pub(super) last_step: Option<LastStep>,
}

/// Written before a complete part file gets its name: tells after a crash whether it got it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LastStep {
    pub(super) path: PathBuf,
    pub(super) size: u64,
    pub(super) sha256: String,
}

impl LastStep {
    /// Whether the complete file is at `path`, by its size and its hash; an error of `check` ends it.
    pub(super) fn is_at<E: From<FilesError>>(
        &self,
        path: &Path,
        check: impl Fn() -> std::result::Result<(), E>,
    ) -> std::result::Result<bool, E> {
        let Some((mut file, size)) = open_regular(File::options().read(true), path) else {
            return Ok(false);
        };
        Ok(size == self.size && hex(&hash_of(&mut file, path, check)?.finalize()) == self.sha256)
    }
}

/// The hash of `file` from where it stands; `path` is for its errors, and one of `check` ends it.
pub(super) fn hash_of<E: From<FilesError>>(
    file: &mut impl Read,
    path: &Path,
    check: impl Fn() -> std::result::Result<(), E>,
) -> std::result::Result<Sha256, E> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        check()?;
        let read = file.read(&mut buf).map_err(|error| io_error(error, path))?;
        if read == 0 {
            return Ok(hasher);
        }
        hasher.update(&buf[..read]);
    }
}

/// The file at `path` with its size, if a regular file is there; a link is not one.
pub(super) fn open_regular(options: &mut OpenOptions, path: &Path) -> Option<(File, u64)> {
    let file = without_following(options).open(path).ok()?;
    let meta = file.metadata().ok().filter(std::fs::Metadata::is_file)?;
    Some((file, meta.len()))
}

/// [`open_regular`] for a part file; not one with a second name. Writing to it would change a file
/// that is not the copy's own, like the one in a snapshot made of links.
pub(super) fn open_part(options: &mut OpenOptions, path: &Path) -> Option<(File, u64)> {
    open_regular(options, path).filter(|(file, _)| of_file(file).is_ok_and(|file| file.links <= 1))
}

impl Interrupted {
    /// The name of the file or folder it copies; of several, the first.
    pub fn name(&self) -> String {
        self.items
            .first()
            .and_then(|item| item.rel.first())
            .cloned()
            .unwrap_or_default()
    }

    pub fn bytes_total(&self) -> u64 {
        self.items.iter().map(|item| item.size).sum()
    }

    /// The bytes that need not be read again.
    pub fn bytes_done(&self) -> u64 {
        let finished: u64 = self.items[..self.state.items_done.min(self.items.len())]
            .iter()
            .map(|item| item.size)
            .sum();
        finished
            + self
                .state
                .current
                .as_ref()
                .map_or(0, |file| file.checkpoint)
    }

    /// Whether the rest has room in `free` bytes. What the part file takes up is there already, also
    /// when its file has to start again; a file that got its name needs nothing. An error of `check`
    /// ends it.
    fn fits(
        &self,
        free: u64,
        check: impl Fn() -> std::result::Result<(), FilesError>,
    ) -> std::result::Result<bool, FilesError> {
        let mut left = self.items.iter().skip(self.state.items_done);
        let Some(file) = &self.state.current else {
            return Ok(left.map(|item| item.size).sum::<u64>() <= free);
        };
        let size = left.next().map_or(0, |item| item.size);
        let after: u64 = left.map(|item| item.size).sum();
        let part = open_part(File::options().read(true), &file.part).map_or(0, |(_, size)| size);
        if after + size.saturating_sub(part) <= free {
            return Ok(true);
        }
        // Reading the whole file is left for when it decides.
        match &file.last_step {
            Some(step) if after <= free => step.is_at(&step.path, check),
            _ => Ok(false),
        }
    }

    /// Whether the copy can go on into `target`, where its folder leads now: it is the same one, still there and
    /// has room for the rest. A missing one is not made anew, as its drive may only be unplugged. An error of
    /// `check` ends it.
    pub fn may_go_on(
        &self,
        target: &Path,
        check: impl Fn() -> std::result::Result<(), FilesError>,
    ) -> std::result::Result<(), FilesError> {
        // The paths of the row would not lie in another one.
        if target != Path::new(&self.target) || !target.is_dir() {
            return Err(FilesError::new(
                FilesErrorCode::NotFound,
                "the target folder is not there",
            ));
        }
        match space(target) {
            Some((_, free)) if !self.fits(free, check)? => Err(FilesError::new(
                FilesErrorCode::NoSpace,
                "not enough free space at the target",
            )),
            _ => Ok(()),
        }
    }

    /// Deletes the part file, see [`remove_part`].
    pub fn remove_part(&self) -> std::io::Result<()> {
        match &self.state.current {
            Some(current) => remove_part(current, Path::new(&self.target)),
            None => Ok(()),
        }
    }
}

/// Deletes the part file of `file`, if it is one of a copy into `target`. One that is gone already is
/// fine, but not when `target` is not there either: its drive may only be unplugged.
pub(super) fn remove_part(file: &Current, target: &Path) -> std::io::Result<()> {
    if !is_part(&file.part, target) {
        log::warn!("files: an interrupted copy names a file that is not its own; it stays");
        return Ok(());
    }
    match std::fs::remove_file(&file.part) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && target.is_dir() => Ok(()),
        done => done,
    }
}

/// Whether `path` is named as a transfer names its part files, below `target`.
fn is_part(path: &Path, target: &Path) -> bool {
    let named = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.starts_with('.'))
        .and_then(|name| name.rsplit_once(".haex-part-"))
        .is_some_and(|(_, id)| Uuid::parse_str(id).is_ok());
    let climbs = path
        .components()
        .any(|part| matches!(part, std::path::Component::ParentDir));
    named && !climbs && path.starts_with(target)
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub(super) fn insert(
    tx: &mut CrdtTransaction<'_>,
    device: Uuid,
    copy: &Interrupted,
    now: i64,
) -> haex_crdt::Result<()> {
    let items = serde_json::to_string(&copy.items).unwrap_or_default();
    tx.execute(
        "INSERT INTO haex_files_interrupted_no_sync \
         (id, vault_device_uuid, source_id, target, items, items_done, checkpoint, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, ?6)",
        params![
            copy.id,
            device.to_string(),
            copy.source_id,
            copy.target,
            items,
            now
        ],
    )?;
    Ok(())
}

pub(super) fn save(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    state: &State,
    now: i64,
) -> haex_crdt::Result<()> {
    let current = state.current.as_ref();
    let last = current.and_then(|file| file.last_step.as_ref());
    tx.execute(
        "UPDATE haex_files_interrupted_no_sync SET items_done = ?2, place = ?3, part = ?4, \
         mark_etag = ?5, checkpoint = ?6, finalizing_path = ?7, final_size = ?8, \
         final_sha256 = ?9, updated_at = ?10, part_sha256 = ?11 WHERE id = ?1",
        params![
            id,
            state.items_done as i64,
            current.map(|file| text(&file.place)),
            current.map(|file| text(&file.part)),
            current.and_then(|file| file.etag.as_deref()),
            current.map_or(0, |file| file.checkpoint) as i64,
            last.map(|step| text(&step.path)),
            last.map(|step| step.size as i64),
            last.map(|step| step.sha256.as_str()),
            now,
            current.and_then(|file| file.part_sha256.as_deref()),
        ],
    )?;
    Ok(())
}

pub fn remove(tx: &mut CrdtTransaction<'_>, id: &str) -> haex_crdt::Result<()> {
    tx.execute(
        "DELETE FROM haex_files_interrupted_no_sync WHERE id = ?1",
        params![id],
    )?;
    Ok(())
}

pub fn load(q: &mut impl Query, device: Uuid, id: &str) -> haex_crdt::Result<Option<Interrupted>> {
    q.query_row(
        &format!(
            "SELECT {COLUMNS} FROM haex_files_interrupted_no_sync \
             WHERE vault_device_uuid = ?1 AND id = ?2"
        ),
        &[&device.to_string(), &id],
        from_row,
    )
}

/// The copies of `device` last written before `before` (Unix milliseconds), oldest first.
pub fn list(q: &mut impl Query, device: Uuid, before: i64) -> haex_crdt::Result<Vec<Interrupted>> {
    q.query_map(
        &format!(
            "SELECT {COLUMNS} FROM haex_files_interrupted_no_sync \
             WHERE vault_device_uuid = ?1 AND updated_at < ?2 ORDER BY updated_at, id"
        ),
        &[&device.to_string(), &before],
        from_row,
    )
}

fn from_row(row: &Row<'_>) -> haex_crdt::rusqlite::Result<Interrupted> {
    let items: String = row.get(3)?;
    let items = serde_json::from_str(&items).map_err(|error| {
        haex_crdt::rusqlite::Error::FromSqlConversionFailure(3, Type::Text, Box::new(error))
    })?;
    let path = |column| {
        row.get::<_, Option<String>>(column)
            .map(|path| path.map(PathBuf::from))
    };
    let last_step = match (path(9)?, row.get::<_, Option<i64>>(10)?, row.get(11)?) {
        (Some(path), Some(size), Some(sha256)) => Some(LastStep {
            path,
            size: size as u64,
            sha256,
        }),
        _ => None,
    };
    let current = match (path(5)?, path(6)?) {
        (Some(place), Some(part)) => Some(Current {
            place,
            part,
            etag: row.get(7)?,
            checkpoint: row.get::<_, i64>(8)? as u64,
            part_sha256: row.get(12)?,
            last_step,
        }),
        _ => None,
    };
    Ok(Interrupted {
        id: row.get(0)?,
        source_id: row.get(1)?,
        target: row.get(2)?,
        items,
        state: State {
            items_done: row.get::<_, i64>(4)? as usize,
            current,
        },
    })
}

/// Deletes the partial data and the row of `copy`, as the user asked. The row stays when the part file
/// cannot go, so it can be tried again; without the target folder it goes, or it could never be
/// discarded once the folder is deleted.
pub fn discard(db: &VaultDb, copy: &Interrupted) -> Result<()> {
    match copy.remove_part() {
        Err(error) if Path::new(&copy.target).is_dir() => return Err(error.into()),
        _ => {}
    }
    db.write_blocking(|tx| remove(tx, &copy.id))
}

/// Discards the copies of `device` that were not continued within 30 days, when the vault opens
/// (FR-016). One the window goes on with meanwhile stays, and one whose target is not there. Never
/// fails the opening; what is left is tried at the next one.
pub fn discard_expired(db: &VaultDb, transfers: &TransferManager, device: Uuid, now: i64) {
    let list_expired = || db.read_blocking(|q| list(q, device, now - MAX_AGE_MS));
    let expired = match list_expired() {
        Ok(expired) => expired,
        Err(error) => {
            log::warn!("files: could not read the interrupted copies: {error}");
            return;
        }
    };
    for Interrupted { id, .. } in expired {
        let Some(_reserved) = transfers.reserve(&id) else {
            continue;
        };
        // Read again: it may have gone on and stopped since the list was read.
        let discarded = list_expired().and_then(|still| {
            let copy = still.iter().find(|copy| copy.id == id);
            match copy.filter(|copy| Path::new(&copy.target).is_dir()) {
                Some(copy) => {
                    copy.remove_part()?;
                    discard(db, copy)
                }
                None => Ok(()),
            }
        });
        if let Err(error) = discarded {
            log::warn!("files: an expired copy could not be removed: {error}");
        }
    }
}

#[cfg(test)]
#[path = "interrupted_tests.rs"]
mod tests;
