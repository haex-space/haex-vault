//! `open_instance` — unlock an existing vault as the process's one active instance.
//!
//! Contract: `tauri-commands.md` §`open_instance`. One app process serves at most one vault
//! session (spec 013 FR-010, ADR 0003): opening or creating while one is already active or a
//! close is under way is refused, checked before any path is resolved. Typed open failures are
//! preserved for the frontend so it can distinguish an incorrect passphrase, a missing vault,
//! and storage/compatibility failures.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use filetime::{set_file_mtime, FileTime};
use haex_crdt::{rusqlite, Database, Error as CrdtError};
use serde::Deserialize;
use tauri::{AppHandle, Runtime, State};
use ts_rs::TS;

use crate::chat::events::emit_model_load_status;
use crate::chat::session::ChatState;
use crate::error::{HaexError, Result};
use crate::identity::installation_id_path;
use crate::locks::lock_or_recover;
use crate::state::{ActiveInstanceHandle, AppState};
use crate::voice::VoiceState;

use super::events::emit_instance_list_changed;
use super::info::InstanceInfo;
use super::lock_retry::{retry_while_locked, OPEN_RETRY_POLL_INTERVAL, OPEN_RETRY_WINDOW};
use super::passphrase::Passphrase;
use super::paths::{
    get_app_local_data, get_instance_path, get_pending_marker_path, validate_instance_name,
};
use super::vault_config::vault_config;

#[derive(Debug, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct OpenInstanceArgs {
    pub name: String,
    #[ts(type = "string")]
    pub passphrase: Passphrase,
}

/// Everything `open_instance` does up to and including publishing the opened vault as the active
/// instance — generic over `R: Runtime`, not the concrete `AppHandle`, so a test can call it with
/// `tauri::test::MockRuntime`'s handle instead of a real, windowed one (spec 013 T053). Returns
/// the vault's own database path, so the command wrapper's tail (mtime, events — all of
/// which need the real running app) does not have to resolve it a second time.
///
/// A refusal from [`crate::vault_gate::VaultGate::ensure_can_open`] is the first thing checked,
/// before any path is even computed (spec 013 FR-010). A failed unlock (wrong passphrase) fails
/// before [`AppState::install`] ever runs, so it never touches the gate: [`VaultGate::begin_session`]
/// only moves `Idle` to `Active` once the database has genuinely opened.
pub async fn open_instance_core<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    chat: &ChatState,
    name: &str,
    passphrase: Passphrase,
) -> Result<PathBuf> {
    open_with_shared(app, state, chat, name, Arc::new(passphrase)).await
}

/// [`open_instance_core`] for a passphrase that is already shared: the one of a finished link is
/// still held by its [`LinkJoin`](crate::sync::link::join_task::LinkJoin) (spec 127, FR-019).
async fn open_with_shared<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    chat: &ChatState,
    name: &str,
    passphrase: Arc<Passphrase>,
) -> Result<PathBuf> {
    state.gate().ensure_can_open()?;
    let _operation = chat.acquire_operation()?;
    validate_instance_name(name)?;

    let db_path = get_instance_path(app, name)?;
    let pending_marker = get_pending_marker_path(&db_path);
    let app_local_data = get_app_local_data(app)?;
    let installation_id_file = installation_id_path(&app_local_data);

    let check_path = db_path.clone();
    let (found, pending) = tauri::async_runtime::spawn_blocking(move || {
        let pending = pending_marker.exists() || super::paused::is_paused(&check_path);
        (check_path.exists(), pending)
    })
    .await
    .map_err(|e| HaexError::Io {
        reason: format!("vault check task failed: {e}"),
    })?;
    if !found {
        return Err(HaexError::NotFound {
            name: name.to_string(),
        });
    }
    // A pending marker means Genesis for this name never completed —
    // treat the file as non-instance until startup cleanup runs.
    // A vault whose link is paused is not an instance either, until the link has finished.
    if pending {
        return Err(HaexError::NotFound {
            name: name.to_string(),
        });
    }

    // Shared, not duplicated: `Passphrase` deliberately has no `Clone` (see its own doc comment),
    // so a retry attempt clones the `Arc` pointer, never the secret bytes — one buffer exists in
    // memory for however many attempts this open takes. `db_path` itself is cloned once here so
    // the retry closure can own its copy while the outer `db_path` still returns below.
    let retry_path = db_path.clone();
    let token = state.gate().token();
    let candidate = retry_while_locked(
        &token,
        OPEN_RETRY_WINDOW,
        OPEN_RETRY_POLL_INTERVAL,
        move || {
            // The candidate is validated without holding `active_instance`, so a failed unlock
            // leaves the gate untouched (see the doc comment above); this also holds across
            // retries — nothing is published until one attempt actually succeeds.
            let open_path = retry_path.clone();
            let open_installation_id_file = installation_id_file.clone();
            let passphrase = passphrase.clone();
            async move {
                tauri::async_runtime::spawn_blocking(move || {
                    open_existing_database(
                        passphrase.as_str(),
                        &open_path,
                        &open_installation_id_file,
                    )
                })
                .await
                .map_err(|e| HaexError::CrdtInit {
                    reason: format!("database open task failed: {e}"),
                })?
            }
        },
    )
    .await?;

    let (open_app, open_db, open_path, open_name) = (
        app.clone(),
        Arc::clone(&candidate),
        db_path.clone(),
        name.to_owned(),
    );
    tauri::async_runtime::spawn_blocking(move || {
        // Spec 043: the fingerprint beside the vault, so an imported copy of it is recognised.
        super::vault_id::write(&open_path, &open_db)?;
        // Spec 112: a deletion of device-local data that the last run left half done is finished
        // or undone before the vault is published, so no writer sees the folder in between.
        crate::local_data::recover::recover_on_open(&open_app, &open_db, &open_name);
        let paths = super::paths::vault_paths(&open_app)?;
        if let Err(error) = crate::brain::ports::clear_staging_for_open(&paths, &open_name) {
            log::warn!("could not clear interrupted brain blob writes: {error}");
        }
        Ok::<_, HaexError>(())
    })
    .await
    .map_err(|e| HaexError::Io {
        reason: format!("vault open task failed: {e}"),
    })??;
    state.install(
        ActiveInstanceHandle {
            name: name.to_string(),
            database: candidate,
        },
        || {
            *lock_or_recover(&chat.session) = None;
            Ok(())
        },
    )?;
    Ok(db_path)
}

/// Opens an encrypted instance and makes it the active application instance.
#[tauri::command]
pub async fn open_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: State<'_, ChatState>,
    voice: State<'_, VoiceState>,
    args: OpenInstanceArgs,
) -> Result<InstanceInfo> {
    let OpenInstanceArgs { name, passphrase } = args;
    open_and_start(app, &state, &chat, &voice, name, Arc::new(passphrase)).await
}

/// Opens the vault `name` and starts everything that runs while a vault is open. The one way to do
/// so, for [`open_instance`] and for a vault whose link has just finished (spec 127, FR-019).
pub(crate) async fn open_and_start(
    app: AppHandle,
    state: &AppState,
    chat: &ChatState,
    voice: &VoiceState,
    name: String,
    passphrase: Arc<Passphrase>,
) -> Result<InstanceInfo> {
    let db_path = open_with_shared(&app, state, chat, &name, passphrase).await?;
    // Spec 043 FR-011a: the screen capture protection of this device, before anything shows.
    if let Ok(db) = state.database() {
        crate::privacy::screen_capture::apply_for_vault(&app, &db).await;
    }
    super::session_services::start(&app, state, chat).await;
    // Spec 055 FR-037: the models of every provider are read again.
    crate::providers::refresh_all::start_after_open(&app, state);
    // Spec 034: the password manager tidies its binary data once per open.
    crate::passwords::maintenance::start_after_open(state);
    // Spec 051: the address book tidies its photos once per open.
    crate::contacts::maintenance::start_after_open(state);
    // Spec 066 FR-050: recordings of deleted own voices go after a week.
    crate::tts::clone_commands::start_after_open(state);
    // Spec 051 (FR-020): the sync with the phone's address book catches up.
    crate::contacts::phone::trigger::start(&app);
    // Spec 060 (research R9): links other haex-vault processes got for this vault.
    crate::deep_link::start_for_active_instance(&app);
    // Spec 017: files of removed extensions are freed after their grace period.
    crate::extensions::registry::blobs::start_after_open(state);

    chat.bump_vault_generation();
    voice.invalidate_stt_cache().await;
    emit_model_load_status(&app, chat);

    // Refresh mtime so `list_instances` shows this instance at the top.
    let _ = tauri::async_runtime::spawn_blocking(move || set_file_mtime(&db_path, FileTime::now()))
        .await;

    let info = InstanceInfo {
        name: name.clone(),
        alias: None,
        last_access: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
    };
    emit_instance_list_changed(&app, "opened", Some(name));
    Ok(info)
}

/// Opens an existing database with the lifecycle command's runtime configuration.
pub(super) fn open_existing_database(
    passphrase: &str,
    db_path: &Path,
    installation_id_file: &Path,
) -> Result<Arc<Database>> {
    // Parallel branches renumbered some migrations, and a vault opened by such a branch keeps the
    // old journal names. haex-crdt reports the first name its source lacks, so retry with each
    // reported old name until the source matches the journal; the SQL is identical.
    let mut legacy: Vec<String> = Vec::new();
    let opened = loop {
        let mut config = vault_config(passphrase, db_path, installation_id_file, false);
        if !legacy.is_empty() {
            config.migration_source =
                crate::identity::haex_migration_source_with_legacy_names(&legacy);
        }
        match Database::open(config) {
            Err(CrdtError::MigrationMissingFromSource { name, .. })
                if crate::identity::is_legacy_migration_name(&name) && !legacy.contains(&name) =>
            {
                legacy.push(name);
            }
            other => break other,
        }
    };

    match opened {
        Ok(db) => {
            // Spec 022: secure_delete, legacy cleanup and the one-time VACUUM, before the
            // frontend sees the vault. Logs and carries on on failure.
            crate::storage::maintenance::run_after_open(&db);
            // Spec 118: parked groups and progress of the old sync move into haex-crdt.
            crate::sync::legacy_park_import::run_after_open(&db);
            // Spec 024: vault identity, device keys, first device list and content key.
            crate::sync::genesis::run_after_open(&db, installation_id_file, false);
            // Spec 118 US4: values of other devices that were signed as the own get signed again.
            crate::sync::attested_repair::run_after_open(&db);
            // Spec 069: a vault from before the marketplace gets the preset (research R10).
            crate::marketplace::seed::ensure_preset(&db);
            Ok(Arc::new(db))
        }
        Err(e) if is_wrong_passphrase(&e) => Err(HaexError::WrongPassphrase),
        // A held `fs2` lock maps to `VaultAlreadyOpenElsewhere` in `From<CrdtError>`.
        Err(e) => {
            // The frontend folds several kinds into one message; the log keeps the real one.
            log::warn!("open vault failed: {e}");
            Err(HaexError::from(e))
        }
    }
}

/// SQLCipher rejects a bad key by reporting `SQLITE_NOTADB` from the first page read, wherever
/// in haex-crdt's open path that read happens.
pub(super) fn is_wrong_passphrase(err: &haex_crdt::Error) -> bool {
    err.sqlite_error()
        .and_then(rusqlite::Error::sqlite_error_code)
        == Some(rusqlite::ErrorCode::NotADatabase)
}
