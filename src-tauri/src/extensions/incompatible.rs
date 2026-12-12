//! Installed extension tables that break haex-crdt's key rule (spec 118, FR-005b).
//!
//! haex-crdt 0.6 refuses to open a store with a synced table whose primary key is not one
//! `NOT NULL` column that is no foreign key. haex-vault migrates its own tables (FR-002); an
//! extension installed before the rule can own such a table. Its data stays on this device, out of
//! the sync: before the crate checks the key rule, the bootstrap hook drops the table's CRDT
//! triggers and columns, so the crate no longer counts it as synced. The table keeps its name and
//! rows.
//!
//! The extension does not start while it owns such a table ([`owns_one`]). Its pending migrations
//! still run first, so a new version can move the rows into a table keyed by `id` (for example
//! with `crdt_derived_id`) and drop the old one; once none is left, it starts again. The old table
//! can be read and dropped, not changed: haex-crdt rewrites every write to a table whose name does
//! not end in `_no_sync` for the CRDT columns it no longer has, so a value is changed on the way,
//! in the `SELECT` of the move. Changes other devices send for the table wait in the extension's
//! hold scope.

use haex_crdt::crdt::columns::{COLUMN_HLCS_COLUMN, COLUMN_SIGS_COLUMN, HLC_TIMESTAMP_COLUMN};
use haex_crdt::db::error::DatabaseError;
use haex_crdt::rusqlite::{params, Transaction};
use haex_crdt::{CrdtSetupError, Result as CrdtResult, TABLE_CRDT_DIRTY_TABLES};

use crate::extensions::ids::TablePrefix;
use crate::storage::query::Query;
use crate::sync::hold_policy::extension_table;

/// The error kind an extension's state shows while it owns a table out of the sync.
pub const INCOMPATIBLE_TABLE: &str = "incompatible_table";

/// Takes every synced extension table whose key breaks haex-crdt's rule out of the sync and
/// returns their names. Runs in the bootstrap hook, before the crate checks the rule.
pub fn take_out_of_sync(tx: &Transaction<'_>) -> CrdtResult<Vec<String>> {
    let mut taken = Vec::new();
    for table in haex_crdt::discover_crdt_tables(tx)? {
        if extension_table(&table).is_none() || !breaks_key_rule(tx, &table)? {
            continue;
        }
        take_out(tx, &table)?;
        log::warn!(
            "extension table {table} breaks the key rule of the sync: it stays on this device, \
             out of the sync, until its extension moves the rows into a table keyed by one column"
        );
        taken.push(table);
    }
    Ok(taken)
}

/// Whether haex-crdt refuses `table`'s key. The crate's own trigger setup decides, inside a
/// savepoint that is rolled back, so the rule stays the crate's.
fn breaks_key_rule(tx: &Transaction<'_>, table: &str) -> CrdtResult<bool> {
    tx.execute_batch("SAVEPOINT haex_key_rule_probe")
        .map_err(DatabaseError::from)?;
    let setup = haex_crdt::setup_triggers_for_table(tx, table, true);
    tx.execute_batch("ROLLBACK TO haex_key_rule_probe; RELEASE haex_key_rule_probe")
        .map_err(DatabaseError::from)?;
    match setup {
        Ok(_) => Ok(false),
        Err(
            CrdtSetupError::PrimaryKeyMissing { .. }
            | CrdtSetupError::PrimaryKeyComposite { .. }
            | CrdtSetupError::PrimaryKeyForeignKey { .. }
            | CrdtSetupError::PrimaryKeyNullable { .. },
        ) => Ok(true),
        Err(other) => Err(DatabaseError::from(other).into()),
    }
}

/// Drops the CRDT triggers and columns of `table` and its mark for the scanner.
fn take_out(tx: &Transaction<'_>, table: &str) -> CrdtResult<()> {
    haex_crdt::drop_triggers_for_table(tx, table).map_err(DatabaseError::from)?;
    for column in [HLC_TIMESTAMP_COLUMN, COLUMN_HLCS_COLUMN, COLUMN_SIGS_COLUMN] {
        let present: bool = tx
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
                params![table, column],
                |r| r.get(0),
            )
            .map_err(DatabaseError::from)?;
        if present {
            tx.execute(
                &format!("ALTER TABLE \"{table}\" DROP COLUMN \"{column}\""),
                [],
            )
            .map_err(DatabaseError::from)?;
        }
    }
    tx.execute(
        &format!("DELETE FROM {TABLE_CRDT_DIRTY_TABLES} WHERE table_name = ?1"),
        params![table],
    )
    .map_err(DatabaseError::from)?;
    Ok(())
}

/// Whether the extension with the tables `prefix` owns a table out of the sync: a table of the
/// prefix, not device-local by name, without the CRDT columns.
pub fn owns_one(q: &mut impl Query, prefix: &TablePrefix) -> haex_crdt::Result<bool> {
    let tables: Vec<(String, String)> = q.query_map(
        "SELECT name, sql FROM sqlite_master WHERE type = 'table'",
        &[],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(tables.into_iter().any(|(name, sql)| {
        !name.ends_with("_no_sync")
            && !sql.contains(HLC_TIMESTAMP_COLUMN)
            && extension_table(&name).is_some_and(|table| table.prefix == *prefix)
    }))
}

#[cfg(test)]
#[path = "incompatible_tests.rs"]
mod tests;
