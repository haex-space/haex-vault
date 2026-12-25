//! The one-time move of parked groups and stored progress into haex-crdt (spec 118, FR-011,
//! research R7).
//!
//! Before haex-crdt 0.6, haex-vault parked the groups of extension tables it could not apply in
//! `sync_parked_groups_no_sync` and kept its progress per origin in `sync_progress_no_sync`. The
//! crate holds and counts both now. On the first open after the update, this step hands the old
//! rows over and drops the tables only if every unsigned change's HLC origin can be bound to this
//! device. Otherwise it leaves the legacy tables and progress untouched:
//!
//! 1. every parked group goes to `import_held`, with the extension prefix as its scope, its
//!    reason, and the refetch flag of a group marked to be fetched again;
//! 2. the stored vector goes to `import_progress`;
//! 3. when all groups can be signed safely, both tables are dropped in one write.
//!
//! The parked changes carry no signature, and the crate refuses an unsigned change on its first
//! retry. A change can be signed only when its HLC origin belongs to this device; otherwise the
//! original author key is unavailable and import fails before writing or dropping either source
//! table. A change that already carries a signature keeps it. The step is safe to run again after
//! an interruption: an imported group replaces the same group, progress never falls, and the
//! tables go last. A vault created after the update has empty tables, and the step only drops them.

use std::collections::BTreeSet;
use std::sync::Arc;

use haex_crdt::rusqlite::params;
use haex_crdt::{
    AuthContext, Authorization, ColumnChange, Database, GuardedWriteOptions, HeldReason,
    ImportedGroup, SignatureProvider, SqlGuard,
};
use uuid::Uuid;

use crate::storage::query::{self, Query};
use crate::sync::column_signer::DeviceSigner;
use crate::sync::hold_policy::{AWAITING_PURGE, DEV_VERSION};
use crate::sync::keys;
use crate::sync::progress::Vector;

/// The table haex-vault parked groups in.
const PARKED_TABLE: &str = "sync_parked_groups_no_sync";
/// The table haex-vault kept its progress in.
const PROGRESS_TABLE: &str = "sync_progress_no_sync";

/// What [`import`] moved.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Imported {
    /// Parked groups now held by the crate.
    pub groups: usize,
    /// Parked rows that could not move: unreadable or mixing deliveries. The stored progress of
    /// their origins stays behind, so the peers send those origins again.
    pub skipped: usize,
    /// Origins whose stored progress moved.
    pub origins: usize,
}

/// One row of the old table.
struct Parked {
    hlc: String,
    prefix: String,
    tables: String,
    blob: Vec<u8>,
    reason: String,
}

/// Runs [`import`] after a vault opened; logs a failure and carries on, since the tables stay and
/// the next open tries again.
pub fn run_after_open(db: &Database) {
    match import(db) {
        Ok(imported) if imported.groups + imported.skipped + imported.origins > 0 => log::info!(
            "sync: moved {} parked groups and the progress of {} origins into haex-crdt \
             ({} groups could not move)",
            imported.groups,
            imported.origins,
            imported.skipped
        ),
        Ok(_) => {}
        Err(error) => log::warn!("sync: moving the parked groups into haex-crdt failed: {error}"),
    }
}

/// Moves the parked groups and the stored progress into the crate and drops both tables; does
/// nothing when the tables are gone.
pub fn import(db: &Database) -> haex_crdt::Result<Imported> {
    let Some((parked, stored)) = query::read(db, |r| read_old(r))? else {
        return Ok(Imported::default());
    };
    let mut imported = Imported::default();
    let mut groups = Vec::with_capacity(parked.len());
    let mut skipped_origins = BTreeSet::new();
    if !parked.is_empty() {
        let signer = DeviceSigner::of(db)
            .map_err(|error| haex_crdt::Error::consumer(error.to_string()))?
            .ok_or_else(|| {
                haex_crdt::Error::consumer("sync: no signature provider to sign the parked groups")
            })?;
        for row in parked {
            let origin = crate::sync::progress::origin_of(&row.hlc);
            match imported_group(&signer, row)? {
                Some(group) => groups.push(group),
                None => {
                    imported.skipped += 1;
                    skipped_origins.extend(origin);
                }
            }
        }
    }
    // A row that could not move is gone with the table. Its origin's progress is left out, so
    // the peers send that origin again instead of counting the row as received.
    let stored: Vector = stored
        .into_iter()
        .filter(|(origin, _)| !skipped_origins.contains(origin))
        .collect();
    imported.groups = db.import_held(groups)?;
    imported.origins = stored.len();
    db.import_progress(&stored)?;
    drop_tables(db)?;
    Ok(imported)
}

/// The parked rows, oldest first, and the stored progress; `None` once the tables are gone.
fn read_old(q: &mut impl Query) -> haex_crdt::Result<Option<(Vec<Parked>, Vector)>> {
    let present: Option<i64> = q.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        params![PARKED_TABLE],
        |r| r.get(0),
    )?;
    if present.unwrap_or(0) == 0 {
        return Ok(None);
    }
    let parked = q.query_map(
        &format!(
            "SELECT hlc, extension_prefix, tables, group_blob, reason FROM {PARKED_TABLE} \
             ORDER BY id"
        ),
        &[],
        |r| {
            Ok(Parked {
                hlc: r.get(0)?,
                prefix: r.get(1)?,
                tables: r.get(2)?,
                blob: r.get(3)?,
                reason: r.get(4)?,
            })
        },
    )?;
    let stored: Vec<(String, String)> = q.query_map(
        &format!("SELECT origin, max_hlc FROM {PROGRESS_TABLE}"),
        &[],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let stored = stored
        .into_iter()
        .filter_map(|(origin, hlc)| Some((Uuid::parse_str(&origin).ok()?, hlc)))
        .collect();
    Ok(Some((parked, stored)))
}

/// The crate's group for a parked row, its changes signed; `None` for a row it cannot hold.
fn imported_group(signer: &DeviceSigner, row: Parked) -> haex_crdt::Result<Option<ImportedGroup>> {
    let mut changes: Vec<ColumnChange> = match serde_json::from_slice(&row.blob) {
        Ok(changes) => changes,
        Err(error) => {
            log::warn!("sync: parked group {} is unreadable: {error}", row.hlc);
            return Ok(None);
        }
    };
    if changes.is_empty() || changes.iter().any(|c| c.delivery_hlc() != row.hlc) {
        log::warn!(
            "sync: parked group {} has no changes or mixes deliveries",
            row.hlc
        );
        return Ok(None);
    }
    for change in &mut changes {
        if change.sig.is_none() {
            let origin = crate::sync::progress::origin_of(&change.hlc_timestamp);
            if origin != signer.device_uuid() {
                return Err(haex_crdt::Error::consumer(
                    "sync: cannot re-sign a legacy parked change without its original device key; old sync tables were retained",
                ));
            }
            let preimage = haex_crdt::column_sig_preimage(change);
            let signature = signer.sign_column(&preimage)?;
            change.sig = Some(serde_json::Value::String(keys::hex(&signature)));
        }
    }
    let tables: Vec<String> = serde_json::from_str(&row.tables).unwrap_or_default();
    let (reason, refetch) = reason_of(&row.reason, &tables, &changes);
    Ok(Some(ImportedGroup {
        changes,
        scope: Some(row.prefix),
        reason,
        refetch,
    }))
}

/// The crate's reason for one of the old ones (research R8), and whether the group is marked to
/// be fetched again. The crate asks its policy again on the next retry, so a reason that is only
/// approximate here, such as the column of `missing_column`, is replaced by the current one.
fn reason_of(reason: &str, tables: &[String], changes: &[ColumnChange]) -> (HeldReason, bool) {
    // A table of the row, else the first change's.
    let first = changes
        .iter()
        .find(|c| tables.iter().any(|t| t.eq_ignore_ascii_case(&c.table_name)))
        .or(changes.first());
    let table = || {
        tables
            .first()
            .cloned()
            .or_else(|| first.map(|c| c.table_name.clone()))
            .unwrap_or_default()
    };
    match reason {
        "missing_table" => (HeldReason::MissingTable(table()), false),
        "missing_column" => (
            HeldReason::MissingColumn {
                table: first.map_or_else(table, |c| c.table_name.clone()),
                column: first.map(|c| c.column_name.clone()).unwrap_or_default(),
            },
            false,
        ),
        "after_parked" => (HeldReason::AfterHeld, false),
        "awaiting_purge" => (HeldReason::Policy(AWAITING_PURGE.to_owned()), false),
        "dev_version" => (HeldReason::Policy(DEV_VERSION.to_owned()), false),
        "refetch" => (HeldReason::Refetch, true),
        other => (HeldReason::Policy(other.to_owned()), false),
    }
}

/// Drops both tables in one write; schema mode, since it changes the schema. The crate retries
/// what it holds after such a write.
fn drop_tables(db: &Database) -> haex_crdt::Result<()> {
    let guard = SqlGuard {
        authorizer: Arc::new(|_: &AuthContext<'_>| Authorization::Allow),
        progress: None,
        max_value_bytes: None,
    };
    db.write_guarded_with(
        &guard,
        GuardedWriteOptions {
            schema_mode: true,
            local: false,
        },
        |tx| {
            tx.execute(&format!("DROP TABLE IF EXISTS {PARKED_TABLE}"), &[])?;
            tx.execute(&format!("DROP TABLE IF EXISTS {PROGRESS_TABLE}"), &[])?;
            Ok(())
        },
    )
}

#[cfg(test)]
#[path = "legacy_park_import_tests.rs"]
mod tests;
