//! What runs left in the tables of results of extensions (spec 111, contracts/test-extension.md).
//!
//! The app deletes an extension's rows of a run once it has stored them. When that delete fails, or
//! the app ends during a run, the rows stay. They go at the start of the next vault session, when no
//! run can be active, and with the run they belong to. Every extension's table counts, also of an
//! extension that is switched off since: its name ends in `__selftest_results_no_sync` and it has a
//! `run_id`. Names compare without regard to case, as SQLite resolves them.
//!
//! A table that another table references is left alone: deleting its rows would change (cascade,
//! null) or fail on data the self-test does not own.

use haex_crdt::rusqlite::{self, params, Connection};
use haex_crdt::Database;

use super::extension_discovery::TABLE;
use super::run_log::TARGET;
use crate::extensions::ids::TABLE_SEPARATOR;

/// The tables of results of all extensions in the vault that may be emptied.
pub fn buffer_tables(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let suffix = format!("{TABLE_SEPARATOR}{TABLE}");
    let mut names = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    names.retain(|name| name.to_ascii_lowercase().ends_with(&suffix) && !name.contains('"'));
    let mut tables = Vec::new();
    for name in names {
        let has_run_id = conn
            .prepare("SELECT 1 FROM pragma_table_info(?1) WHERE name = 'run_id' COLLATE NOCASE")?
            .exists(params![name])?;
        if !has_run_id {
            continue;
        }
        let referenced = conn
            .prepare(
                "SELECT 1 FROM sqlite_master AS m, pragma_foreign_key_list(m.name) AS f \
                 WHERE m.type = 'table' AND m.name <> ?1 AND f.\"table\" = ?1 COLLATE NOCASE",
            )?
            .exists(params![name])?;
        if referenced {
            log::warn!(
                target: TARGET,
                "the rows of {name} stay: another table references it"
            );
        } else {
            tables.push(name);
        }
    }
    Ok(tables)
}

/// Deletes the buffered rows of `run_id`, or of every run when `None`, in one transaction on the raw
/// connection; returns how many went. `PRAGMA` does not run in a CRDT transaction.
#[allow(clippy::disallowed_methods)]
pub fn delete_buffered(conn: &Connection, run_id: Option<&str>) -> rusqlite::Result<usize> {
    let tables = buffer_tables(conn)?;
    let tx = conn.unchecked_transaction()?;
    let mut deleted = 0;
    for table in tables {
        deleted += match run_id {
            Some(run_id) => tx.execute(
                &format!("DELETE FROM \"{table}\" WHERE run_id = ?1"),
                params![run_id],
            )?,
            None => tx.execute(&format!("DELETE FROM \"{table}\""), params![])?,
        };
    }
    tx.commit()?;
    Ok(deleted)
}

/// [`delete_buffered`] of every run, for the start of a vault session, when no run can be active.
#[allow(clippy::disallowed_methods)]
pub fn empty_all(db: &Database) -> haex_crdt::Result<usize> {
    db.with_connection(|conn| Ok(delete_buffered(conn, None)?))
}
