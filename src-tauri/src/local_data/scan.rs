//! Sizes and presence of device-local data (spec 112 R8). A table's size is what `dbstat` says its pages
//! and its indexes take; a folder's size is the sum of its files, walked without following links.
//! These functions only read: they take a connection or a path and change nothing.

use std::fs;
use std::io;
use std::path::Path;

use haex_crdt::rusqlite::{params_from_iter, Connection};

/// Whether `name` can stand as a quoted SQLite identifier here: letters, digits, `_` and `-`.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The bytes the pages of `tables` and of their indexes take in this vault file, from SQLite's
/// `dbstat`. A table that does not exist counts 0. Names are matched exactly, not with `LIKE`
/// (`_` is a wildcard there).
pub fn table_bytes(conn: &Connection, tables: &[&str]) -> haex_crdt::rusqlite::Result<u64> {
    if tables.is_empty() {
        return Ok(0);
    }
    let marks = vec!["?"; tables.len()].join(",");
    let sql = format!(
        "SELECT COALESCE(SUM(pgsize), 0) FROM dbstat WHERE name IN \
         (SELECT name FROM sqlite_master WHERE tbl_name IN ({marks}))"
    );
    let bytes: i64 = conn.query_row(&sql, params_from_iter(tables.iter()), |row| row.get(0))?;
    Ok(u64::try_from(bytes).unwrap_or(0))
}

/// Whether `table` holds at least one row. Independent of the pages it allocates: an emptied table
/// keeps pages until the file is compacted. A table that does not exist, or a name that is not a plain
/// identifier, has no data.
pub fn table_has_data(conn: &Connection, table: &str) -> haex_crdt::rusqlite::Result<bool> {
    if !is_plain_name(table) {
        return Ok(false);
    }
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get(0),
    )?;
    if exists == 0 {
        return Ok(false);
    }
    let found: i64 = conn.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM \"{table}\")"),
        [],
        |row| row.get(0),
    )?;
    Ok(found != 0)
}

/// The bytes the free pages inside the vault file take: what a compaction gives back.
pub fn free_in_file(conn: &Connection) -> haex_crdt::rusqlite::Result<u64> {
    let free: i64 = conn.query_row("PRAGMA freelist_count", [], |row| row.get(0))?;
    let page: i64 = conn.query_row("PRAGMA page_size", [], |row| row.get(0))?;
    Ok(u64::try_from(free.saturating_mul(page)).unwrap_or(0))
}

/// The bytes of the files under `path` (or of the one file at `path`). A path that does not exist is 0.
/// Links are not followed, and a file that vanishes during the walk is skipped.
pub fn folder_bytes(path: &Path) -> io::Result<u64> {
    walk(path, &mut |size| size)
}

/// Whether any file under `path` is not empty. Independent of allocated bytes.
pub fn folder_has_data(path: &Path) -> io::Result<bool> {
    walk(path, &mut |size| u64::from(size > 0)).map(|count| count > 0)
}

/// Sums `weight(size)` over the files under `path`.
fn walk(path: &Path, weight: &mut dyn FnMut(u64) -> u64) -> io::Result<u64> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    if meta.file_type().is_symlink() {
        return Ok(0);
    }
    if meta.is_file() {
        return Ok(weight(meta.len()));
    }
    if !meta.is_dir() {
        return Ok(0);
    }
    let mut entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    entries.try_fold(0u64, |total, entry| {
        let entry = match entry {
            Ok(entry) => entry,
            // A directory can disappear after read_dir starts. Ignore that race; report
            // other iteration failures so an unreadable tree is never reported as empty.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(total),
            Err(error) => return Err(error),
        };
        walk(&entry.path(), &mut *weight).map(|size| total.saturating_add(size))
    })
}
