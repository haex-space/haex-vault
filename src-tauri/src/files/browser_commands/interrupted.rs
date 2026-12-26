//! Copies from another device that the closing of the vault interrupted (spec 125 US4, FR-016): the
//! window lists them, goes on with one or discards it.

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime, State};
use ts_rs::TS;

use super::{blocking, device_path, window_storage};
use crate::files::access::Want;
use crate::files::state::FilesState;
use crate::files::transfer::interrupted::{self, Interrupted};
use crate::files::transfer::{KeptIn, Reserved, TransferEvent, TransferManager};
use crate::files::{FilesError, FilesErrorCode, SourceRef};
use crate::state::AppState;

/// A copy the window can go on with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct InterruptedCopy {
    pub id: String,
    /// The storage id of the other device or the share.
    pub source_id: String,
    pub name: String,
    #[ts(type = "number")]
    pub bytes_done: u64,
    #[ts(type = "number")]
    pub bytes_total: u64,
}

impl From<&Interrupted> for InterruptedCopy {
    fn from(copy: &Interrupted) -> Self {
        Self {
            id: copy.id.clone(),
            source_id: copy.source_id.clone(),
            name: copy.name(),
            bytes_done: copy.bytes_done(),
            bytes_total: copy.bytes_total(),
        }
    }
}

/// Where this session notes its copies; `None` leaves them unnoted, which never stops a copy.
pub(super) fn kept_in<R: Runtime>(app: &AppHandle<R>, state: &AppState) -> Option<KeptIn> {
    let db = state.database().ok()?;
    match crate::storage::wm_session_commands::current_device_uuid(app, &db) {
        Ok(device) => Some(KeptIn { db, device }),
        Err(error) => {
            log::warn!("files: no device, copies are not kept for later: {error}");
            None
        }
    }
}

fn needed<R: Runtime>(app: &AppHandle<R>, state: &AppState) -> Result<KeptIn, FilesError> {
    kept_in(app, state).ok_or_else(|| FilesError::new(FilesErrorCode::Unsupported, "no open vault"))
}

fn unreadable(error: crate::error::HaexError) -> FilesError {
    log::warn!("files: the interrupted copies are not available: {error}");
    FilesError::new(
        FilesErrorCode::Unsupported,
        "the interrupted copies are not available",
    )
}

/// The copy `id`, taken until the caller is done with it; not one that runs or is taken already.
async fn copy_of(
    kept: &KeptIn,
    transfers: &TransferManager,
    id: String,
) -> Result<(Reserved, Interrupted), FilesError> {
    let gone = || FilesError::new(FilesErrorCode::NotFound, "no such interrupted copy");
    let reserved = transfers.reserve(&id).ok_or_else(gone)?;
    let device = kept.device;
    let found = kept
        .db
        .read(move |q| interrupted::load(q, device, &id))
        .await
        .map_err(unreadable)?;
    Ok((reserved, found.ok_or_else(gone)?))
}

/// The copies an earlier session left, oldest first.
#[tauri::command]
pub async fn files_interrupted_list(
    app: AppHandle,
    state: State<'_, AppState>,
    transfers: State<'_, TransferManager>,
) -> Result<Vec<InterruptedCopy>, FilesError> {
    let KeptIn { db, device } = needed(&app, &state)?;
    let copies = db
        .read(move |q| interrupted::list(q, device, i64::MAX))
        .await
        .map_err(unreadable)?;
    Ok(copies
        .iter()
        .filter(|copy| !transfers.knows(&copy.id))
        .map(InterruptedCopy::from)
        .collect())
}

/// Goes on with the copy `id`; its progress comes through `channel`. Its folder is checked as at the
/// start, and there must be room for the rest.
#[tauri::command]
pub async fn files_interrupted_continue(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    transfers: State<'_, TransferManager>,
    id: String,
    channel: Channel<TransferEvent>,
) -> Result<String, FilesError> {
    let kept = needed(&app, &state)?;
    let (_reserved, copy) = copy_of(&kept, &transfers, id).await?;
    let target = device_path(&files, &SourceRef::Device, &copy.target, Want::Write)?;
    let from = window_storage(&app, &state, &files, &copy.source_id).await?;
    let (folder, closing) = (target.clone(), state.gate().token());
    // It may read a whole file, which a closing vault does not wait for.
    let check = move || {
        if closing.is_cancelled() {
            return Err(FilesError::new(
                FilesErrorCode::Unsupported,
                "the vault is closing",
            ));
        }
        Ok(())
    };
    let copy = blocking(move || match crate::files::local::drives::space(&folder) {
        Some((_, free)) if !copy.fits(free, check)? => Err(FilesError::new(
            FilesErrorCode::NoSpace,
            "not enough free space at the target",
        )),
        _ => Ok(copy),
    })
    .await?;
    let target = target.to_string_lossy().into_owned();
    transfers.go_on(state.gate(), copy, from, target, kept, channel)
}

/// Deletes the partial data of the copy `id` and forgets it.
#[tauri::command]
pub async fn files_interrupted_discard(
    app: AppHandle,
    state: State<'_, AppState>,
    transfers: State<'_, TransferManager>,
    id: String,
) -> Result<(), FilesError> {
    let kept = needed(&app, &state)?;
    let (_reserved, copy) = copy_of(&kept, &transfers, id).await?;
    blocking(move || interrupted::discard(&kept.db, &copy).map_err(unreadable)).await
}

/// Discards what was not continued within 30 days, beside the rest of the opening.
pub(crate) fn discard_expired<R: Runtime>(app: &AppHandle<R>, state: &AppState) {
    let Some(KeptIn { db, device }) = kept_in(app, state) else {
        return;
    };
    let Some(transfers) = app.try_state::<TransferManager>() else {
        return;
    };
    let transfers = transfers.inner().clone();
    let now = crate::diagnostic_log::now_ms();
    let spawned = state
        .gate()
        .spawn_blocking(move || interrupted::discard_expired(&db, &transfers, device, now));
    if let Err(error) = spawned {
        log::warn!("files: the expired copies were not looked for: {error}");
    }
}
