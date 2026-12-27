//! The vault a new installation creates to join a link (spec 024,
//! FR-024, FR-025, research R11).
//!
//! It is created like any vault, with the user's own passphrase, but with no
//! identity of its own: the vault identity, the data and the device list
//! come from the main device. It is not published as the active instance
//! while the link runs. Until the link finished, [`LinkVault::discard`]
//! leaves nothing behind; only [`LinkVault::keep`] turns it into a vault the
//! user can open.

use std::path::PathBuf;
use std::sync::Arc;

use haex_crdt::Database;
use tauri::{AppHandle, Runtime};

use crate::error::{HaexError, Result};
use crate::identity::{installation_id_path, HaexBootstrap};
use crate::instances::cleanup::take_back;
use crate::instances::passphrase::Passphrase;
use crate::instances::paths::{
    get_app_local_data, get_instance_path, get_pending_marker_path, validate_instance_name,
};
use crate::instances::paused;
use crate::instances::reserve::reserve;
use crate::instances::vault_config::{vault_config, vault_config_with};
use crate::sync::keys::{self, DeviceKeys};

/// A vault being filled by a link.
pub struct LinkVault {
    pub name: String,
    pub db: Arc<Database>,
    /// This installation's keys in the new vault.
    pub keys: DeviceKeys,
    db_path: PathBuf,
    pending_marker: PathBuf,
}

impl LinkVault {
    /// Creates the empty vault `name` under `passphrase`, with this
    /// installation's device keys and `device_name` as its alias. The
    /// `.pending` marker stays until [`LinkVault::keep`], so a crash
    /// mid-link is cleaned up on the next start like a half-made vault.
    pub async fn create<R: Runtime>(
        app: &AppHandle<R>,
        name: &str,
        device_name: &str,
        passphrase: Arc<Passphrase>,
    ) -> Result<Self> {
        validate_instance_name(name)?;
        passphrase.validate_new()?;
        let db_path = get_instance_path(app, name)?;
        let pending_marker = get_pending_marker_path(&db_path);
        let installation_id_file = installation_id_path(&get_app_local_data(app)?);
        reserve(&db_path).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => HaexError::NameConflict {
                name: name.to_string(),
            },
            _ => HaexError::from(e),
        })?;

        let (open_path, id_file, alias) = (
            db_path.clone(),
            installation_id_file.clone(),
            device_name.to_string(),
        );
        let opened = tauri::async_runtime::spawn_blocking(move || {
            open_empty(passphrase.as_str(), &open_path, &id_file, &alias)
        })
        .await;
        let cleanup = || {
            take_back(&db_path);
        };
        match opened {
            Ok(Ok((db, keys))) => Ok(Self {
                name: name.to_string(),
                db,
                keys,
                db_path,
                pending_marker,
            }),
            Ok(Err(e)) => {
                cleanup();
                Err(e)
            }
            Err(e) => {
                cleanup();
                Err(HaexError::CrdtInit {
                    reason: format!("database open task failed: {e}"),
                })
            }
        }
    }

    /// The link finished: closes the vault and lets it stay. It opens like any other, with the
    /// passphrase chosen for it, which [`LinkJoin`](crate::sync::link::join_task::LinkJoin) still
    /// has at that moment (spec 127, FR-019).
    pub fn keep(self) -> Result<()> {
        let Self {
            db,
            db_path,
            pending_marker,
            ..
        } = self;
        drop(db);
        // A vault that was paused has the other marker; either may be gone already.
        match std::fs::remove_file(pending_marker) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        paused::clear(&db_path)?;
        Ok(())
    }

    /// The link waits for the main device (spec 106): the vault keeps what it holds and carries the
    /// `.paused` marker instead of the `.pending` one, so the next start does not take it back
    /// while the retention time lasts. `started_at_ms` is the start of the transfer.
    pub fn mark_paused(&self, started_at_ms: i64) -> Result<()> {
        paused::mark_paused(&self.db_path, started_at_ms)?;
        Ok(())
    }

    /// Opens the paused vault `name` again, after the app was closed, with its own passphrase.
    /// Nothing is made new: the vault identity, the data and the list are the main device's, and
    /// the keys are the ones this installation made for it. A wrong passphrase is
    /// `WrongPassphrase`; a name without a vault that is paused and young enough is `NotFound`.
    pub async fn reopen<R: Runtime>(
        app: &AppHandle<R>,
        name: &str,
        passphrase: Arc<Passphrase>,
    ) -> Result<Self> {
        validate_instance_name(name)?;
        let db_path = get_instance_path(app, name)?;
        let not_found = || HaexError::NotFound {
            name: name.to_string(),
        };
        let check_path = db_path.clone();
        let continuable = tauri::async_runtime::spawn_blocking(move || {
            check_path.is_file()
                && paused::is_paused(&check_path)
                && !paused::is_expired(&check_path, std::time::SystemTime::now())
        })
        .await
        .map_err(|e| HaexError::Io {
            reason: format!("vault check task failed: {e}"),
        })?;
        if !continuable {
            return Err(not_found());
        }
        let installation_id_file = installation_id_path(&get_app_local_data(app)?);
        let (open_path, id_file) = (db_path.clone(), installation_id_file);
        let (db, keys) = tauri::async_runtime::spawn_blocking(move || {
            reopen_database(passphrase.as_str(), &open_path, &id_file)
        })
        .await
        .map_err(|e| HaexError::CrdtInit {
            reason: format!("database open task failed: {e}"),
        })??;
        Ok(Self {
            name: name.to_string(),
            db,
            keys,
            pending_marker: get_pending_marker_path(&db_path),
            db_path,
        })
    }

    /// Writes why the link ended into `link-failure.log` in the data folder, next to the `vaults`
    /// folder. The diagnostic log of a vault is attached only after unlocking and goes with the
    /// vault folder when the link fails, so without this the new device keeps no trace of the
    /// reason. Never fails the link.
    pub fn note_failure(&self, reason: &str) {
        use std::io::Write as _;
        // `<data>/vaults/<name>/<database file>`.
        let Some(root) = self.db_path.ancestors().nth(3) else {
            return;
        };
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("link-failure.log"))
            .and_then(|mut file| writeln!(file, "[unix {seconds}] {}: {reason}", self.name));
        if let Err(error) = written {
            log::warn!("sync: the reason a link ended could not be written: {error}");
        }
    }

    /// The link did not finish: closes the vault and removes it.
    pub fn discard(self) {
        let Self { db, db_path, .. } = self;
        drop(db);
        take_back(&db_path);
    }
}

/// Opens a partly filled vault again: no genesis (the identity comes from the main device), and
/// the keys this installation made for it, which are only read back.
fn reopen_database(
    passphrase: &str,
    db_path: &std::path::Path,
    installation_id_file: &std::path::Path,
) -> Result<(Arc<Database>, DeviceKeys)> {
    let config = vault_config(passphrase, db_path, installation_id_file, false);
    let db = match Database::open(config) {
        Ok(db) => db,
        Err(e) if super::open::is_wrong_passphrase(&e) => return Err(HaexError::WrongPassphrase),
        Err(e) => return Err(HaexError::from(e)),
    };
    crate::storage::maintenance::run_after_open(&db);
    crate::sync::legacy_park_import::run_after_open(&db);
    let installation = crate::identity::read_or_mint_installation_uuid(installation_id_file)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let keys = db.write(|tx| keys::ensure_device_keys(tx, installation, now))?;
    Ok((Arc::new(db), keys))
}

/// Opens the new vault with no genesis and creates this installation's keys.
fn open_empty(
    passphrase: &str,
    db_path: &std::path::Path,
    installation_id_file: &std::path::Path,
    alias: &str,
) -> Result<(Arc<Database>, DeviceKeys)> {
    let config = vault_config_with(
        passphrase,
        db_path,
        HaexBootstrap::new(installation_id_file.to_path_buf()).with_alias(alias),
        true,
    );
    let db = Database::open(config)?;
    crate::storage::maintenance::run_after_open(&db);
    crate::sync::legacy_park_import::run_after_open(&db);
    let installation = crate::identity::read_or_mint_installation_uuid(installation_id_file)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let keys = db.write(|tx| keys::ensure_device_keys(tx, installation, now))?;
    Ok((Arc::new(db), keys))
}

#[cfg(test)]
#[path = "link_vault_test_support.rs"]
mod test_support;

#[cfg(test)]
#[path = "link_vault_tests.rs"]
mod tests;
