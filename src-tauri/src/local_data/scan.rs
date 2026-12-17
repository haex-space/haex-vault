//! Sizes and presence of device-local data (spec 112 R8). A table's size is what `dbstat` says its pages
//! and its indexes take; a folder's size is the sum of its files, walked without following links.
//! These functions only read: they take a connection or a path and change nothing.

use std::fs;
use std::io;
use std::path::Path;

use haex_crdt::rusqlite::{Connection, ToSql};
use haex_crdt::ReadOnlyConnection;

/// What the sizes need from a database: one number and a list of names. A plain connection (tests)
/// and the read-only view of the vault (the page) both give it.
pub trait Read {
    fn number(&self, sql: &str, params: &[&dyn ToSql]) -> haex_crdt::rusqlite::Result<i64>;
    fn names(&self, sql: &str) -> haex_crdt::rusqlite::Result<Vec<String>>;
}

impl Read for Connection {
    fn number(&self, sql: &str, params: &[&dyn ToSql]) -> haex_crdt::rusqlite::Result<i64> {
        self.query_row(sql, params, |row| row.get(0))
    }

    fn names(&self, sql: &str) -> haex_crdt::rusqlite::Result<Vec<String>> {
        self.prepare(sql)?
            .query_map([], |row| row.get(0))?
            .collect()
    }
}

impl Read for ReadOnlyConnection<'_> {
    fn number(&self, sql: &str, params: &[&dyn ToSql]) -> haex_crdt::rusqlite::Result<i64> {
        self.query_row(sql, params, |row| row.get(0))
    }

    fn names(&self, sql: &str) -> haex_crdt::rusqlite::Result<Vec<String>> {
        self.query_map(sql, [], |row| row.get(0))
    }
}

/// Whether `name` can stand as a quoted SQLite identifier here: letters, digits, `_` and `-`.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The bytes the pages of `tables`, their indexes and (for virtual tables) their shadow tables and
/// indexes take in this vault file, from SQLite's `dbstat`. A table that does not exist counts 0.
/// Requested names are matched exactly, not with `LIKE` (`_` is a wildcard there).
pub fn table_bytes(conn: &impl Read, tables: &[&str]) -> haex_crdt::rusqlite::Result<u64> {
    if tables.is_empty() {
        return Ok(0);
    }
    let values = tables
        .iter()
        .enumerate()
        .map(|(index, _)| format!("(?{})", index + 1))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "WITH requested(name) AS (VALUES {values}), \
         virtuals(name) AS ( \
             SELECT master.name FROM sqlite_master AS master \
             JOIN requested ON requested.name = master.name \
             WHERE master.type = 'table' AND master.sql LIKE 'CREATE VIRTUAL TABLE%' \
         ), \
         shadows(name) AS ( \
             SELECT master.name FROM sqlite_master AS master \
             WHERE master.type = 'table' AND master.sql NOT LIKE 'CREATE VIRTUAL TABLE%' \
               AND EXISTS ( \
                   SELECT 1 FROM virtuals \
                   WHERE substr(master.name, 1, length(virtuals.name) + 1) = virtuals.name || '_' \
               ) \
         ), \
         owners(name) AS ( \
             SELECT name FROM sqlite_master WHERE tbl_name IN (SELECT name FROM requested) \
             UNION SELECT name FROM shadows \
             UNION SELECT name FROM sqlite_master WHERE tbl_name IN (SELECT name FROM shadows) \
         ) \
         SELECT COALESCE(SUM(pgsize), 0) FROM dbstat WHERE name IN (SELECT name FROM owners)"
    );
    let params: Vec<&dyn ToSql> = tables.iter().map(|name| name as &dyn ToSql).collect();
    let bytes = conn.number(&sql, &params)?;
    Ok(u64::try_from(bytes).unwrap_or(0))
}

/// Whether `table` holds at least one row. Independent of the pages it allocates: an emptied table
/// keeps pages until the file is compacted. A table that does not exist, or a name that is not a plain
/// identifier, has no data.
///
/// A virtual table is not read through its module, which may need more than the read-only view of
/// the vault allows (FTS5 asks `PRAGMA data_version`). Its rows are those of its shadow table
/// `<name>_content` (FTS5, FTS4); without one it has no data.
pub fn table_has_data(conn: &impl Read, table: &str) -> haex_crdt::rusqlite::Result<bool> {
    if !is_plain_name(table) {
        return Ok(false);
    }
    let exists = conn.number(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        &[&table],
    )?;
    if exists == 0 {
        return Ok(false);
    }
    let is_virtual = conn.number(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1 \
         AND sql LIKE 'CREATE VIRTUAL TABLE%'",
        &[&table],
    )?;
    if is_virtual != 0 {
        return table_has_data(conn, &format!("{table}_content"));
    }
    let found = conn.number(&format!("SELECT EXISTS(SELECT 1 FROM \"{table}\")"), &[])?;
    Ok(found != 0)
}

/// The bytes the free pages inside the vault file take: what a compaction gives back.
pub fn free_in_file(conn: &impl Read) -> haex_crdt::rusqlite::Result<u64> {
    let free = conn.number("PRAGMA freelist_count", &[])?;
    // `PRAGMA page_size` answers with text on the encrypted vault; the first page says its size too.
    let page = conn.number(
        "SELECT pgsize FROM dbstat WHERE name = 'sqlite_schema' LIMIT 1",
        &[],
    )?;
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

/// The bytes of the entries directly under `dir` for which `include(path, is_dir)` says yes, each
/// walked like [`folder_bytes`]. A `dir` that does not exist is 0. Used for what lies in a managed folder
/// beside the folders a variant names.
pub fn children_bytes(dir: &Path, include: &dyn Fn(&Path, bool) -> bool) -> io::Result<u64> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    let mut total = 0u64;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let path = entry.path();
        let is_dir = match fs::symlink_metadata(&path) {
            Ok(meta) => meta.is_dir(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if include(&path, is_dir) {
            total = total.saturating_add(folder_bytes(&path)?);
        }
    }
    Ok(total)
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
