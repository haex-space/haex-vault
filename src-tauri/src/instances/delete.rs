//! `delete_instance`: deletes a vault from this device for good (spec 001 US6, FR-023a–f).
//!
//! Contract: `specs/001-frontend-onboarding/contracts/tauri-commands.md` § `delete_instance`,
//! research R-D1.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::Deserialize;
use tauri::{AppHandle, State};
use ts_rs::TS;

use crate::error::{HaexError, Result};
use crate::state::AppState;

use super::cleanup::take_back;
use super::events::emit_instance_list_changed;
use super::paths::{get_pending_marker_path, validate_instance_name, vault_paths};
use super::paused::{self, is_paused};
use super::vault_lock::{probe, Probe};
use super::vault_paths::VaultPaths;

#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct DeleteInstanceArgs {
    pub name: String,
}

/// Deletes the vault `name` with its whole folder. `active` is the vault open in this process.
///
/// While the vault's lock is held, the `.pending` marker is written and the database removed:
/// from then on nobody opens the vault, neither a process that checks the marker nor one that
/// passed that check and waits for the lock (it finds no database, and opening never creates
/// one). The lock file itself only goes after the lock is let go, since Windows keeps an open file.
/// A file the OS refuses afterwards leaves the marker, and the startup cleanup finishes the folder.
pub fn delete_vault(paths: &VaultPaths, name: &str, active: Option<&str>) -> Result<()> {
    validate_instance_name(name)?;
    if active == Some(name) {
        return Err(HaexError::InstanceActive {
            name: name.to_string(),
        });
    }
    let database = paths.database(name);
    let marker = get_pending_marker_path(&database);
    if !database.is_file() || marker.exists() || is_paused(&database) {
        return Err(HaexError::NotFound {
            name: name.to_string(),
        });
    }

    remove_database(&database)?;

    if !take_back(&database) {
        log::warn!("vault deleted, its leftovers wait for the next startup cleanup");
    }
    Ok(())
}

/// Removes the vault `name` whose link is paused (spec 106), like [`delete_vault`] does: not
/// while another process holds it, which may be the one that links into it.
pub fn remove_paused_vault(database: &Path, name: &str) -> Result<()> {
    if !is_paused(database) {
        return Err(HaexError::NotFound {
            name: name.to_string(),
        });
    }
    remove_database(database)?;
    if !take_back(database) {
        return Err(HaexError::Io {
            reason: "the vault could not be removed completely".into(),
        });
    }
    Ok(())
}

/// Takes the vault's lock, writes the `.pending` marker and removes the database under it. The
/// marker of a paused link goes before the database: cut off in between, the vault is one to finish
/// deleting, not a paused one without a database. A database already gone is no error.
fn remove_database(database: &Path) -> Result<()> {
    let guard = match probe(database).map_err(|reason| HaexError::Io { reason })? {
        Probe::Free(guard) => guard,
        Probe::Held => return Err(HaexError::VaultAlreadyOpenElsewhere),
    };
    let marker = get_pending_marker_path(database);
    fs::write(&marker, b"")?;
    let was_paused = is_paused(database);
    if let Err(error) = paused::clear(database) {
        // The paused marker counts more than the pending one, so nothing has changed yet.
        let _ = fs::remove_file(&marker);
        return Err(error.into());
    }
    if let Err(error) = fs::remove_file(database) {
        if error.kind() == ErrorKind::NotFound {
            drop(guard);
            return Ok(());
        }
        if was_paused {
            // Without its paused marker a half-filled vault would look like a whole one.
            return Err(HaexError::Io {
                reason: format!(
                    "could not remove the vault database ({error}); the next start finishes it"
                ),
            });
        }
        // Keep the marker if rollback cannot remove it: startup will finish the explicit delete
        // request rather than exposing a vault whose state is uncertain.
        if let Err(marker_error) = fs::remove_file(&marker) {
            return Err(HaexError::Io {
                reason: format!(
                    "could not remove the vault database ({error}); deletion remains pending because its marker could not be removed ({marker_error})"
                ),
            });
        }
        return Err(error.into());
    }
    drop(guard);
    Ok(())
}

/// Tauri command: deletes the vault `args.name` and tells the list.
#[tauri::command]
pub async fn delete_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    args: DeleteInstanceArgs,
) -> Result<()> {
    let paths = vault_paths(&app)?;
    let active = state.active_name()?;
    let name = args.name;
    let deleted = name.clone();
    tauri::async_runtime::spawn_blocking(move || delete_vault(&paths, &name, active.as_deref()))
        .await
        .map_err(|error| HaexError::Io {
            reason: format!("delete task failed: {error}"),
        })??;
    emit_instance_list_changed(&app, "deleted", Some(deleted));
    Ok(())
}

#[cfg(test)]
#[path = "delete_tests.rs"]
mod tests;
