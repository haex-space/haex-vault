//! Installed extension tables that break the extension key rule (spec 118, FR-005b).
//!
//! Synced extension tables need one `NOT NULL` primary-key column that is not a foreign key.
//! haex-vault migrates its own tables (FR-002); an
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
//!
//! haex-crdt also refuses a synced table with a `UNIQUE` index over `NOT NULL` columns only, unless
//! the index is a merge index, named `..._merge`. An index an extension created under its own
//! name is renamed to `<name>_vault_merge` on the way, here for an installed table and in `sql::migrate` for a new one.
//! A `UNIQUE` rule that has no name of its own (inline in the table), or that is partial or covers
//! an expression, cannot be renamed into one: its table leaves the sync like one with a bad key.

use haex_crdt::crdt::columns::{COLUMN_HLCS_COLUMN, COLUMN_SIGS_COLUMN, HLC_TIMESTAMP_COLUMN};
use haex_crdt::db::error::DatabaseError;
use haex_crdt::rusqlite::{params, Transaction};
use haex_crdt::{CrdtSetupError, Result as CrdtResult, UniqueIndexReason, TABLE_CRDT_DIRTY_TABLES};

use crate::extensions::ids::TablePrefix;
use crate::storage::query::Query;
use crate::sync::hold_policy::extension_table;

/// The error kind an extension's state shows while it owns a table out of the sync.
pub const INCOMPATIBLE_TABLE: &str = "incompatible_table";

/// What a renamed unique index gets appended. It ends in `_merge`, so haex-crdt merges two rows
/// that collide on it into one. The `_vault` part is reserved for this rename, so a name with it
/// says which index it was renamed from and never names an index an extension made itself.
pub(crate) const MERGE_INDEX_SUFFIX: &str = "_vault_merge";

/// Takes every synced extension table that breaks haex-crdt's rules out of the sync and returns
/// their names; a unique index that only lacks the name of a merge index is renamed instead.
/// Runs in the bootstrap hook, before the crate checks the rules.
pub fn take_out_of_sync(tx: &Transaction<'_>) -> CrdtResult<Vec<String>> {
    let mut taken = Vec::new();
    for table in haex_crdt::discover_crdt_tables(tx)? {
        if extension_table(&table).is_none() || !breaks_sync_rules(tx, &table)? {
            continue;
        }
        take_out(tx, &table)?;
        log::warn!(
            "extension table {table} breaks the key or unique rules of the sync: it stays on this \
             device, out of the sync, until its extension moves the rows into a table that keeps them"
        );
        taken.push(table);
    }
    Ok(taken)
}

/// haex-crdt's own check of `table`, without a trace: its setup in a savepoint that rolls back.
fn probe(tx: &Transaction<'_>, table: &str) -> CrdtResult<Result<(), CrdtSetupError>> {
    tx.execute_batch("SAVEPOINT haex_key_rule_probe")
        .map_err(DatabaseError::from)?;
    let setup = haex_crdt::setup_triggers_for_table(tx, table, true);
    tx.execute_batch("ROLLBACK TO haex_key_rule_probe; RELEASE haex_key_rule_probe")
        .map_err(DatabaseError::from)?;
    Ok(setup.map(drop))
}

/// Whether `table` breaks spec 118, after its unique indexes became merge indexes where they can.
/// haex-crdt decides on its own rules; this project's single-column, non-foreign-key rule comes on
/// top, as newer CRDT versions allow more.
fn breaks_sync_rules(tx: &Transaction<'_>, table: &str) -> CrdtResult<bool> {
    let mut setup = probe(tx, table)?;
    // Each round renames one index, and the crate never names a renamed one again.
    while let Err(CrdtSetupError::UniqueIndexUnresolvable {
        index_name,
        reason: UniqueIndexReason::NotNullWithoutMerge,
        ..
    }) = &setup
    {
        if !rename_to_merge_index(tx, table, index_name)? {
            return Ok(true);
        }
        setup = probe(tx, table)?;
    }
    match setup {
        Ok(()) => {
            let keys = {
                let mut statement =
                    tx.prepare("SELECT name FROM pragma_table_info(?1) WHERE pk > 0 ORDER BY pk")?;
                let keys = statement
                    .query_map(params![table], |row| row.get::<_, String>(0))?
                    .collect::<haex_crdt::rusqlite::Result<Vec<_>>>()?;
                keys
            };
            if keys.len() != 1 {
                return Ok(true);
            }
            let foreign_key: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM pragma_foreign_key_list(?1) WHERE \"from\" = ?2)",
                params![table, keys[0].as_str()],
                |row| row.get(0),
            )?;
            Ok(foreign_key)
        }
        Err(
            CrdtSetupError::PrimaryKeyMissing { .. }
            | CrdtSetupError::PrimaryKeyNullable { .. }
            | CrdtSetupError::PrimaryKeyCollation { .. }
            | CrdtSetupError::MissingMembershipColumn { .. }
            | CrdtSetupError::UniqueIndexUnresolvable { .. },
        ) => Ok(true),
        Err(other) => Err(DatabaseError::from(other).into()),
    }
}

/// Recreates the unique index `index` of `table`, whose columns are all plain and `NOT NULL`, as
/// `<index>_vault_merge`. `false`, with nothing changed, for an inline `UNIQUE`, whose index SQLite
/// neither renames nor drops, and when the new name is taken.
fn rename_to_merge_index(tx: &Transaction<'_>, table: &str, index: &str) -> CrdtResult<bool> {
    let merge_index = format!("{index}{MERGE_INDEX_SUFFIX}");
    let renameable: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_index_list(?1) WHERE name = ?2 AND origin = 'c') \
         AND NOT EXISTS (SELECT 1 FROM sqlite_master WHERE name = ?3 COLLATE NOCASE)",
        params![table, index, merge_index],
        |row| row.get(0),
    )?;
    if !renameable {
        return Ok(false);
    }
    let columns: Vec<String> = {
        let mut statement = tx.prepare(
            "SELECT name, coll, \"desc\" FROM pragma_index_xinfo(?1) WHERE key = 1 ORDER BY seqno",
        )?;
        let rows = statement.query_map(params![index], |row| {
            let direction = if row.get(2)? { " DESC" } else { "" };
            Ok(format!(
                "{} COLLATE {}{direction}",
                quoted(&row.get::<_, String>(0)?),
                quoted(&row.get::<_, String>(1)?)
            ))
        })?;
        rows.collect::<haex_crdt::rusqlite::Result<_>>()?
    };
    tx.execute_batch(&format!(
        "DROP INDEX {}; CREATE UNIQUE INDEX {} ON {} ({});",
        quoted(index),
        quoted(&merge_index),
        quoted(table),
        columns.join(", ")
    ))?;
    log::info!("unique index {index} of extension table {table} is now a merge index");
    Ok(true)
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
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
