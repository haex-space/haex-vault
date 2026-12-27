//! What a run that was cut off leaves behind, put right at the start of the next vault session
//! (spec 111 R9, FR-018): runs still marked `running` become `interrupted`, the scratch folder of
//! earlier runs is emptied, what runs left in the tables of extensions goes, and the diagnostic log
//! level goes back to what it was before the run.
//!
//! A run changes no row that syncs, so there is nothing to reset in the vault itself.

use std::io;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::declaration;
use super::extension_buffers;
use super::extension_files;
use super::run_log::{DiagnosticLevel, LogLevelControl, TARGET};
use super::store;
use crate::diagnostic_log::level::LogLevel;
use crate::diagnostic_log::now_ms;
use crate::error::{HaexError, Result};
use crate::local_data::folders::LocalFolder;
use crate::vault_gate::VaultDb;

/// What the cleanup did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cleaned {
    pub runs_interrupted: usize,
    /// Entries (files and folders) removed from the scratch folder.
    pub scratch_removed: usize,
    /// Rows removed from the tables of results of extensions.
    pub buffered_removed: usize,
    pub level_restored: bool,
}

/// Removes what is in `scratch` and keeps the folder. A folder that is not there holds nothing.
fn empty_folder(scratch: &Path) -> io::Result<usize> {
    let entries = match std::fs::read_dir(scratch) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    let mut removed = 0;
    for entry in entries {
        let path = entry?.path();
        if path.is_dir() {
            std::fs::remove_dir_all(&path)?;
        } else {
            std::fs::remove_file(&path)?;
        }
        removed += 1;
    }
    Ok(removed)
}

/// Where the runs of `vault` write under the scratch folder `root`. The cache is shared by every
/// process of the app, so each vault empties only its own.
pub fn scratch_of(root: &Path, vault: &str) -> PathBuf {
    root.join(vault)
}

/// The run this vault was cut off in, if its id is one.
async fn cut_off_run(db: &VaultDb) -> Result<Option<Uuid>> {
    let state = db.read(|q| declaration::read_state(q)).await?;
    Ok(state.active_run.and_then(|id| Uuid::parse_str(&id).ok()))
}

async fn remove_folder(folder: PathBuf) -> Result<()> {
    tokio::task::spawn_blocking(move || extension_files::remove(&folder))
        .await
        .map_err(|error| HaexError::Io {
            reason: error.to_string(),
        })?
        .map_err(HaexError::from)
}

/// Removes the scratch folder of a run cut off by a version that wrote it directly below `root`,
/// not below the vault's own folder. Call it before [`at_start`], which forgets the run.
pub async fn reclaim_old_scratch(db: &VaultDb, root: &Path) -> Result<()> {
    let Some(run_id) = cut_off_run(db).await? else {
        return Ok(());
    };
    let folder = root.join(run_id.to_string());
    remove_folder(folder).await
}

/// Removes the test files of the run this vault was cut off in (research A5). They lie in the
/// system's temporary directory, which other instances use too, so only that run's folder goes.
/// Call it before [`at_start`], which forgets the run.
pub async fn reclaim_test_files(db: &VaultDb, temp: &Path) -> Result<()> {
    let Some(run_id) = cut_off_run(db).await? else {
        return Ok(());
    };
    let folder = extension_files::folder(temp, &run_id.to_string());
    remove_folder(folder).await
}

/// Cleans up after a run that did not end. Call it when the vault session starts, before a run can.
pub async fn at_start(
    db: &VaultDb,
    scratch: &Path,
    level: &dyn LogLevelControl,
    now_ms: i64,
) -> Result<Cleaned> {
    let runs_interrupted = db
        .write(move |tx| store::interrupt_running(tx, now_ms))
        .await?;

    let folder = scratch.to_path_buf();
    let scratch_result = tokio::task::spawn_blocking(move || empty_folder(&folder))
        .await
        .map_err(|error| HaexError::InvalidInput {
            reason: format!("the scratch folder could not be emptied: {error}"),
        })
        .and_then(|result| {
            result.map_err(|error| HaexError::InvalidInput {
                reason: format!("the scratch folder could not be emptied: {error}"),
            })
        });

    let vault = db.clone();
    let buffered_result = tokio::task::spawn_blocking(move || extension_buffers::empty_all(&vault))
        .await
        .map_err(|error| HaexError::InvalidInput {
            reason: format!("the tables of extensions could not be emptied: {error}"),
        })
        .and_then(|result| result.map_err(HaexError::from));

    let state = db.read(|q| declaration::read_state(q)).await?;
    let mut level_restored = false;
    if state.level_before.as_deref().and_then(LogLevel::parse) == Some(LogLevel::Standard)
        && level.current() != LogLevel::Standard
    {
        level.set(LogLevel::Standard).await?;
        level_restored = true;
    }
    if state.active_run.is_some() || state.level_before.is_some() {
        db.write(declaration::clear_active_run).await?;
    }
    let scratch_removed = scratch_result?;
    let buffered_removed = buffered_result?;
    Ok(Cleaned {
        runs_interrupted,
        scratch_removed,
        buffered_removed,
        level_restored,
    })
}

/// [`at_start`] for the vault that just opened. It never fails the open: what it could not put
/// right is logged and tried again at the next start.
pub async fn run_at_start(app: &tauri::AppHandle, state: &crate::state::AppState) {
    // Keep run admission closed until interrupted-run cleanup and log restoration finish.
    let _startup = match super::guard::RUN.begin_work("startup-cleanup") {
        Ok(running) => running,
        Err(error) => {
            log::warn!(target: TARGET, "self-test cleanup skipped: {error}");
            return;
        }
    };
    let Ok(db) = state.database() else {
        return;
    };
    let Ok(Some(vault)) = state.active_name() else {
        return;
    };
    let scratch = match LocalFolder::SelfTestScratch.in_cache(app) {
        Ok(root) => {
            if let Err(error) = reclaim_old_scratch(&db, &root).await {
                log::warn!(target: TARGET, "self-test cleanup: old scratch files stayed: {error}");
            }
            scratch_of(&root, &vault)
        }
        Err(error) => {
            log::warn!(target: TARGET, "self-test cleanup: no scratch folder: {error}");
            return;
        }
    };
    let level = DiagnosticLevel::new(
        db.clone(),
        state.gate().clone(),
        crate::diagnostic_log::emitter(app),
    );
    if let Err(error) = reclaim_test_files(&db, &std::env::temp_dir()).await {
        log::warn!(target: TARGET, "self-test cleanup: the test files stayed: {error}");
    }
    match at_start(&db, &scratch, &level, now_ms()).await {
        Ok(cleaned) if cleaned != Cleaned::default() => {
            log::info!(target: TARGET, "self-test cleanup: {cleaned:?}");
        }
        Ok(_) => {}
        Err(error) => log::warn!(target: TARGET, "self-test cleanup failed: {error}"),
    }
}
