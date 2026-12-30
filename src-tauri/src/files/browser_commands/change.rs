//! Creating, renaming and transfers (spec 044 US3, US5).

use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use ts_rs::TS;

use super::interrupted::kept_in;
use super::{blocking, device_entry, device_path, ends_of, place_of, Ends, Place};
use crate::files::access::Want;
use crate::files::local::edit::{self, check_name};
use crate::files::state::FilesState;
use crate::files::transfer::local::{prepare, touches_own, Job};
use crate::files::transfer::remote::{prepare_remote, RemoteJob};
use crate::files::transfer::{
    platform_removal, same_device, TransferAnswer, TransferEvent, TransferManager, TransferOp,
};
use crate::files::{Entry, FilesError, FilesErrorCode, SourceRef};
use crate::state::AppState;

/// Creates a folder (FR-017).
#[tauri::command]
pub async fn files_create_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    source: SourceRef,
    path: String,
    name: String,
) -> Result<Entry, FilesError> {
    if let Place::Storage {
        files: storage,
        path,
        device,
    } = place_of(&app, &state, &files, &source, &path, Want::Write).await?
    {
        let entry = storage.create_folder(&path, &name).await?;
        return Ok(Place::entry(device.as_ref(), entry));
    }
    let parent = device_path(&files, &source, &path, Want::Write)?;
    let own = files.own.clone();
    blocking(move || edit::create_folder(&parent, check_name(&name)?, &own)).await
}

/// Creates an empty file.
#[tauri::command]
pub async fn files_create_file(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    source: SourceRef,
    path: String,
    name: String,
) -> Result<Entry, FilesError> {
    if let Place::Storage {
        files: storage,
        path,
        device,
    } = place_of(&app, &state, &files, &source, &path, Want::Write).await?
    {
        let entry = storage.create_file(&path, &name).await?;
        return Ok(Place::entry(device.as_ref(), entry));
    }
    let parent = device_path(&files, &source, &path, Want::Write)?;
    let own = files.own.clone();
    blocking(move || edit::create_file(&parent, check_name(&name)?, &own)).await
}

/// Renames an entry in its folder (FR-017).
#[tauri::command]
pub async fn files_rename(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    source: SourceRef,
    path: String,
    new_name: String,
) -> Result<Entry, FilesError> {
    if let Place::Storage {
        files: storage,
        path,
        device,
    } = place_of(&app, &state, &files, &source, &path, Want::Write).await?
    {
        let entry = storage.rename(&path, &new_name).await?;
        return Ok(Place::entry(device.as_ref(), entry));
    }
    let entry = device_entry(&files, &source, &path, Want::Write)?;
    let own = files.own.clone();
    blocking(move || edit::rename(&entry, check_name(&new_name)?, &own)).await
}

/// Where a copy or move goes.
#[derive(Debug, Clone, serde::Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct TransferTarget {
    pub source: SourceRef,
    pub path: String,
}

/// Copies or moves between sources (US5), or into, out of and within encrypted folders on this
/// device (spec 048 research R17): the ends were checked as for a local transfer (FR-037); the job
/// is listed and checked (into itself, space) before it starts.
async fn start_remote(
    app: &AppHandle,
    state: &AppState,
    transfers: &TransferManager,
    op: TransferOp,
    from: Ends,
    to: Ends,
    channel: Channel<TransferEvent>,
) -> Result<String, FilesError> {
    let (from, sources) = from.side();
    let (to, mut targets) = to.side();
    let job = RemoteJob {
        op,
        from,
        sources,
        to,
        target: targets.pop().unwrap_or_default(),
        known_free: false,
    };
    let (job, plan) = blocking(move || {
        let handle = tokio::runtime::Handle::current();
        let plan = prepare_remote(&job, &handle, |path| {
            crate::files::local::drives::space(path).map(|(_, free)| free)
        })?;
        Ok((job, plan))
    })
    .await?;
    transfers.start_remote(state.gate(), job, plan, kept_in(app, state), channel)
}

/// Checks a transfer of `paths` and starts it (FR-018 to FR-023); refusals before the start
/// (`intoItself`, `noSpace`, `haexOwned`, …) come back as the error.
#[allow(clippy::too_many_arguments)]
async fn start_transfer(
    state: &AppState,
    files: &FilesState,
    transfers: &TransferManager,
    op: TransferOp,
    from: &SourceRef,
    paths: &[String],
    to: Option<TransferTarget>,
    channel: Channel<TransferEvent>,
) -> Result<String, FilesError> {
    // Copying reads the sources; moving and deleting change their folders.
    let want = if op == TransferOp::Copy {
        Want::Read
    } else {
        Want::Write
    };
    let sources = paths
        .iter()
        .map(|path| device_entry(files, from, path, want))
        .collect::<Result<Vec<_>, _>>()?;
    let target = match (op, to) {
        (TransferOp::Delete, _) => None,
        (_, Some(to)) => Some(device_path(files, &to.source, &to.path, Want::Write)?),
        (_, None) => return Err(FilesError::invalid_path("no target folder")),
    };
    let job = Job {
        op,
        sources,
        target,
    };
    if touches_own(&job, &files.own) {
        return Err(FilesError::new(
            FilesErrorCode::HaexOwned,
            "HaexVault's own data is read-only",
        ));
    }
    let (job, totals) = blocking(move || {
        let totals = prepare(
            &job,
            |path| crate::files::local::drives::space(path).map(|(_, free)| free),
            same_device,
        )?;
        Ok((job, totals))
    })
    .await?;
    transfers.start(state.gate(), job, totals, platform_removal(), channel)
}

/// Copies, moves or deletes a selection; the progress comes through `channel`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn files_transfer_start(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    transfers: State<'_, TransferManager>,
    op: TransferOp,
    from: SourceRef,
    paths: Vec<String>,
    to: Option<TransferTarget>,
    channel: Channel<TransferEvent>,
) -> Result<String, FilesError> {
    // Copying reads the sources; moving and deleting change their folders.
    let want = if op == TransferOp::Copy {
        Want::Read
    } else {
        Want::Write
    };
    let mut ends = ends_of(&app, &state, &files, &from, &paths, want).await?;
    if op == TransferOp::Delete {
        if let Some(storage) = ends.storage.take() {
            // A storage has no trash, nor has an encrypted folder on the device: the window asked
            // before (FR-023, spec 048 FR-046).
            return transfers.start_storage_delete(state.gate(), storage, ends.paths, channel);
        }
    }
    let target = match &to {
        Some(to) => Some(target_of(&app, &state, &files, to).await?),
        None => None,
    };
    let crosses = ends.storage.is_some()
        || target
            .as_ref()
            .is_some_and(|target| target.storage.is_some());
    if crosses {
        let to = target.ok_or_else(|| FilesError::invalid_path("no target folder"))?;
        return start_remote(&app, &state, &transfers, op, ends, to, channel).await;
    }
    start_transfer(&state, &files, &transfers, op, &from, &paths, to, channel).await
}

/// The end of a transfer's target folder.
async fn target_of(
    app: &AppHandle,
    state: &AppState,
    files: &FilesState,
    to: &TransferTarget,
) -> Result<Ends, FilesError> {
    let place = place_of(app, state, files, &to.source, &to.path, Want::Write).await?;
    Ok(match place {
        Place::Storage { files, path, .. } => Ends {
            storage: Some(files),
            paths: vec![path],
        },
        Place::Device => Ends {
            storage: None,
            paths: vec![device_path(files, &to.source, &to.path, Want::Write)?
                .to_string_lossy()
                .into_owned()],
        },
    })
}

/// Copies files and folders dropped from the system into a folder (FR-024).
#[tauri::command]
pub async fn files_import_dropped(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    transfers: State<'_, TransferManager>,
    paths: Vec<String>,
    to: TransferTarget,
    channel: Channel<TransferEvent>,
) -> Result<String, FilesError> {
    let target = target_of(&app, &state, &files, &to).await?;
    if target.storage.is_some() {
        let from = ends_of(&app, &state, &files, &SourceRef::Device, &paths, Want::Read).await?;
        let op = TransferOp::Copy;
        return start_remote(&app, &state, &transfers, op, from, target, channel).await;
    }
    start_transfer(
        &state,
        &files,
        &transfers,
        TransferOp::Copy,
        &SourceRef::Device,
        &paths,
        Some(to),
        channel,
    )
    .await
}

/// Answers the question a transfer waits on: a taken name, or files leaving an encrypted folder
/// (spec 048 FR-019, `proceed` or `cancel`).
#[tauri::command]
pub fn files_transfer_answer(
    transfers: State<'_, TransferManager>,
    transfer_id: String,
    choice: TransferAnswer,
    for_all: bool,
) {
    transfers.answer(&transfer_id, choice, for_all);
}

/// Cancels a transfer; nothing half-written stays behind (FR-020).
#[tauri::command]
pub fn files_transfer_cancel(transfers: State<'_, TransferManager>, transfer_id: String) {
    transfers.cancel(&transfer_id);
}

/// Holds a transfer or lets it go on; the window hears it as `paused`.
#[tauri::command]
pub fn files_transfer_pause(
    transfers: State<'_, TransferManager>,
    transfer_id: String,
    paused: bool,
) {
    transfers.pause(&transfer_id, paused);
}

/// Starts a failed transfer again.
#[tauri::command]
pub fn files_transfer_retry(
    app: AppHandle,
    state: State<'_, AppState>,
    transfers: State<'_, TransferManager>,
    transfer_id: String,
) -> Result<(), FilesError> {
    transfers.retry(state.gate(), &transfer_id, kept_in(&app, &state))
}
