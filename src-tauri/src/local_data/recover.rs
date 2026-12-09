//! Finishes or undoes a deletion that the last run left half done (spec 112 R4, SC-006). It runs when a
//! vault opens, before the vault is published, so no writer of a kind can add rows or files between the
//! commit of a deletion and this step.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use haex_crdt::Database;
use tauri::{AppHandle, Runtime};

use super::clear::raw;
use super::clear_folders::{hidden_name, recover};
use super::clear_tables::tables_of;
use super::folders::{LocalFolder, Roots};
use super::scan::table_has_data;
use super::{barrier, KindId};

/// Looks for `<folder>.deleting` of every folder and finishes the deletion (no rows left) or restores
/// the folder (rows remain). It never fails the open: a problem is logged, and a kind whose folder could
/// not be settled is blocked for its writers until the next start.
pub fn recover_on_open<R: Runtime>(app: &AppHandle<R>, db: &Database, vault: &str) {
    let roots = match Roots::from_app(app, Some(vault)) {
        Ok(roots) => roots,
        Err(error) => {
            log::warn!("local data: could not look for an unfinished deletion: {error}");
            return;
        }
    };
    recover_with(&roots, db);
}

/// [`recover_on_open`] for given roots.
pub fn recover_with(roots: &Roots, db: &Database) {
    let mut by_kind: BTreeMap<KindId, Vec<PathBuf>> = BTreeMap::new();
    let mut interrupted = BTreeSet::new();
    for folder in LocalFolder::ALL {
        let Some(path) = folder.path(roots) else {
            continue;
        };
        let kind = folder.kind();
        if hidden_name(&path).symlink_metadata().is_ok() {
            interrupted.insert(kind.clone());
        }
        by_kind.entry(kind).or_default().push(path);
    }
    for kind in interrupted {
        let paths = by_kind.remove(&kind).unwrap_or_default();
        let has_rows = raw(db, |conn| {
            for table in tables_of(conn, &kind)? {
                if table_has_data(conn, &table)? {
                    return Ok(true);
                }
            }
            Ok(false)
        });
        let has_rows = match has_rows {
            Ok(has_rows) => has_rows,
            Err(error) => {
                log::warn!("local data: could not read {kind} to settle a deletion: {error}");
                barrier::block(&kind);
                continue;
            }
        };
        let outcome = recover(&paths, has_rows);
        for restored in &outcome.restored {
            log::info!(
                "local data: restored {} after an interrupted deletion",
                restored.display()
            );
        }
        for removed in &outcome.removed {
            log::info!("local data: finished removing {}", removed.display());
        }
        if !outcome.failed.is_empty() {
            for failed in &outcome.failed {
                log::warn!("local data: {}: {}", failed.what, failed.why);
            }
            barrier::block(&kind);
        }
    }
}
