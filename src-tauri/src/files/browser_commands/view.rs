//! The viewer, thumbnails and opening with the system's app (spec 044 US1, US2).

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, State};
use ts_rs::TS;

use super::{blocking, device_path, place_of, storage_of, window_storage, Place};
use crate::files::access::Want;
#[cfg(desktop)]
use crate::files::encrypted::opened::copy_for_app;
use crate::files::encrypted::ops::file_at;
#[cfg(desktop)]
use crate::files::encrypted::redacted::Redacted;
use crate::files::encrypted::route::{plain_by_memory, route, Located, Route};
use crate::files::encrypted::source::{EncryptedFile, EncryptedFileSource};
use crate::files::kind::{streams, viewer_kind, ViewerKind};
#[cfg(desktop)]
use crate::files::local::ops;
use crate::files::local::text::{read_text, text_from, TextContent, TEXT_LIMIT};
use crate::files::media::MediaServer;
use crate::files::state::FilesState;
use crate::files::storage_source::StorageFiles;
use crate::files::storage_source::{object_key, storage_error};
use crate::files::streaming::{LocalFileSource, StorageFileSource, StreamingSource};
use crate::files::{thumbnails, Entry, EntryKind, FilesError, FilesErrorCode, SourceRef};
#[cfg(desktop)]
use crate::passwords::attachment_view::copy_file_name;
use crate::state::AppState;

/// The text of a file for the viewer, at most 5 MB (FR-015).
#[tauri::command]
pub async fn files_read_text(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    source: SourceRef,
    path: String,
) -> Result<TextContent, FilesError> {
    if let Place::Storage {
        files: storage,
        path,
        ..
    } = place_of(&app, &state, &files, &source, &path, Want::Read).await?
    {
        let entry = storage.stat(&path).await?;
        if entry.kind != EntryKind::File {
            return Err(FilesError::invalid_path("not a file"));
        }
        let bytes = storage
            .read_start(&path, entry.size.unwrap_or(0), TEXT_LIMIT)
            .await?;
        return text_from(bytes, TEXT_LIMIT);
    }
    let real = device_path(&files, &source, &path, Want::Read)?;
    blocking(move || read_text(&real, TEXT_LIMIT)).await
}

/// What the viewer gets for a file (contracts/tauri-commands.md, `files_open`).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct Opened {
    pub kind: ViewerKind,
    /// The media server's URL for image, video, audio and PDF; released with the tab.
    pub url: Option<String>,
    pub entry: Entry,
}

/// Opens a file for the viewer of `tab_id`: images, video, audio and PDF get a URL of the media
/// server (FR-012, FR-016), text is read with [`files_read_text`], the rest is the info view.
#[tauri::command]
pub async fn files_open(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    media: State<'_, MediaServer>,
    source: SourceRef,
    path: String,
    tab_id: String,
) -> Result<Opened, FilesError> {
    if let Place::Storage {
        files: storage,
        path,
        device,
    } = place_of(&app, &state, &files, &source, &path, Want::Read).await?
    {
        let entry = Place::entry(device.as_ref(), storage.stat(&path).await?);
        if entry.kind != EntryKind::File {
            return Err(FilesError::invalid_path("not a file"));
        }
        let kind = viewer_kind(&entry.name);
        let mime = entry
            .mime
            .clone()
            .unwrap_or_else(|| "application/octet-stream".to_owned());
        let source: Option<Arc<dyn StreamingSource>> = match route(&storage, &path).await? {
            Route::Encrypted(at) if streams(kind) => {
                let (folder, version) = file_at(&storage, &at).await?;
                let file = EncryptedFile::open(&storage, folder, &version).await?;
                Some(Arc::new(EncryptedFileSource::new(file, mime)))
            }
            Route::Encrypted(at) => {
                file_at(&storage, &at).await?;
                None
            }
            Route::Plain if streams(kind) => Some(Arc::new(StorageFileSource::new(
                storage.store().clone(),
                storage.access().clone(),
                object_key(&path)?,
                entry.size.unwrap_or(0),
                mime,
            ))),
            Route::Plain => None,
        };
        // A source on this device is found when its drive is released (spec 064 research R9).
        let url = source.map(|source| match &device {
            Some(root) => {
                media.register_file(&tab_id, PathBuf::from(root.device_of(&path)), source)
            }
            None => media.register(&tab_id, source),
        });
        return Ok(Opened { kind, url, entry });
    }
    let real = device_path(&files, &source, &path, Want::Read)?;
    let own = files.own.clone();
    let stat_path = real.clone();
    let entry = blocking(move || ops::stat(&stat_path, &own)).await?;
    if entry.kind != EntryKind::File {
        return Err(FilesError::invalid_path("not a file"));
    }
    let kind = viewer_kind(&entry.name);
    let url = streams(kind).then(|| {
        let mime = entry
            .mime
            .clone()
            .unwrap_or_else(|| "application/octet-stream".to_owned());
        media.register_file(
            &tab_id,
            real.clone(),
            Arc::new(LocalFileSource::new(real, mime)),
        )
    });
    Ok(Opened { kind, url, entry })
}

/// The largest image of a storage haex-vault downloads for a thumbnail.
const STORAGE_THUMBNAIL_LIMIT: u64 = 50 * 1024 * 1024;

/// Ends one URL of [`files_open`].
#[tauri::command]
pub fn files_release(media: State<'_, MediaServer>, url: String) {
    media.release(&url);
}

/// Ends every URL of a tab; the window calls it when the tab's file browser goes away.
#[tauri::command]
pub fn files_release_tab(media: State<'_, MediaServer>, tab_id: String) {
    media.release_tab(&tab_id);
}

/// The JPEG thumbnail of an image (FR-005).
#[tauri::command]
pub async fn files_thumbnail(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    source: SourceRef,
    path: String,
    size: u64,
    modified_ms: i64,
) -> Result<Response, FilesError> {
    if let Some(id) = storage_of(&source) {
        let open = || window_storage(&app, &state, &files, id);
        return storage_thumbnail(&files, id, path, size, modified_ms, open)
            .await
            .map(Response::new);
    }
    if let Place::Storage {
        files: storage,
        path,
        device: Some(root),
    } = place_of(&app, &state, &files, &source, &path, Want::Read).await?
    {
        // An image in an encrypted folder on the device: made in memory, never cached on disk.
        let open = || async move { Ok(storage) };
        return storage_thumbnail(&files, &root.storage_id, path, size, modified_ms, open)
            .await
            .map(Response::new);
    }
    let real = device_path(&files, &source, &path, Want::Read)?;
    let cache = files.thumbnails.clone();
    let bytes =
        blocking(move || thumbnails::thumbnail(&cache, "device", &real, size, modified_ms)).await?;
    Ok(Response::new(bytes))
}

/// The thumbnail of `path` in the storage `id`: an image in an encrypted folder is made in memory
/// and kept in memory only (spec 048 FR-026); any other is downloaded beside the disk cache as in
/// spec 044. `open` opens the storage when a thumbnail has to be made.
pub(crate) async fn storage_thumbnail<F, Fut>(
    files: &FilesState,
    id: &str,
    path: String,
    size: u64,
    modified_ms: i64,
    open: F,
) -> Result<Vec<u8>, FilesError>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<StorageFiles, FilesError>>,
{
    let cache = files.thumbnails.clone();
    let label = format!("storage:{id}");
    let key = thumbnails::cache_key(&label, &path, size, modified_ms);
    if let Some(hit) = files.memory_thumbnails.get(&key) {
        return hit;
    }
    // The disk cache only for a path known to be outside encrypted folders (FR-026).
    let plain = plain_by_memory(&files.encrypted, id, &path);
    if plain {
        if let Some(hit) = thumbnails::cached(&cache, &label, &path, size, modified_ms) {
            return hit;
        }
    }
    if size > STORAGE_THUMBNAIL_LIMIT {
        return Err(FilesError::new(
            FilesErrorCode::TooLarge,
            "too large for a thumbnail",
        ));
    }
    let storage = open().await?;
    if let Route::Encrypted(at) = route(&storage, &path).await? {
        let made = memory_thumbnail(&storage, &at).await;
        // A made thumbnail or an image that does not decode; never a damaged or unreachable file.
        if made
            .as_ref()
            .map_or_else(|e| e.code == FilesErrorCode::Broken, |_| true)
        {
            files.memory_thumbnails.put(key, &made);
        }
        return made;
    }
    if !plain {
        if let Some(hit) = thumbnails::cached(&cache, &label, &path, size, modified_ms) {
            return hit;
        }
    }
    let key = object_key(&path)?;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    let mut reader = storage
        .store()
        .get_range(storage.access(), &key, 0, size, deadline)
        .await
        .map_err(storage_error)?;
    let temp = cache.join(format!(".download-{}", uuid::Uuid::new_v4()));
    let downloaded = async {
        tokio::fs::create_dir_all(&cache).await?;
        let mut file = tokio::fs::File::create(&temp).await?;
        tokio::io::copy(&mut reader, &mut file).await?;
        Ok::<(), std::io::Error>(())
    }
    .await;
    if downloaded.is_err() {
        let _ = tokio::fs::remove_file(&temp).await;
        return Err(storage_error(crate::remote_storage::StorageError::Network));
    }
    let bytes = blocking(move || {
        let made = thumbnails::render_into_cache(&cache, &label, &path, size, modified_ms, &temp);
        let _ = std::fs::remove_file(&temp);
        made
    })
    .await?;
    Ok(bytes)
}

/// The thumbnail of an image in an encrypted folder, made in memory: nothing under the thumbnail
/// cache, no download file (spec 048 FR-026).
async fn memory_thumbnail(storage: &StorageFiles, at: &Located) -> Result<Vec<u8>, FilesError> {
    let (folder, version) = file_at(storage, at).await?;
    let file = EncryptedFile::open(storage, folder, &version).await?;
    if file.size() > STORAGE_THUMBNAIL_LIMIT {
        return Err(FilesError::new(
            FilesErrorCode::TooLarge,
            "too large for a thumbnail",
        ));
    }
    let mut bytes = Vec::new();
    let mut at = 0;
    while at < file.size() {
        let end = file
            .size()
            .min(at + crate::files::encrypted::source::WINDOW);
        bytes.extend(file.read(at, end).await?);
        at = end;
    }
    blocking(move || thumbnails::render_bytes(&bytes)).await
}

/// Opens a file with the system's app for it (FR-014). A file of an encrypted folder needs the
/// notice first (spec 048 FR-028): without `confirmed`, and unless "Nicht mehr fragen" was chosen
/// for its folder on this device, the answer is `needsNotice`; `confirmed` with `dont_ask_again`
/// remembers that choice. `with_app` is the id of the app the user chose in "Öffnen mit"
/// (`files_open_apps`) instead of the system's default app. Not on mobiles yet (research R11).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn files_open_system(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    source: SourceRef,
    path: String,
    confirmed: bool,
    dont_ask_again: bool,
    with_app: Option<String>,
) -> Result<(), FilesError> {
    #[cfg(mobile)]
    {
        let _ = (
            app,
            state,
            files,
            source,
            path,
            confirmed,
            dont_ask_again,
            with_app,
        );
        Err(FilesError::new(
            FilesErrorCode::Unsupported,
            "not on this platform yet",
        ))
    }
    #[cfg(desktop)]
    {
        let real = match place_of(&app, &state, &files, &source, &path, Want::Read).await? {
            Place::Storage {
                files: storage,
                path,
                ..
            } => match route(&storage, &path).await? {
                Route::Encrypted(at) => {
                    copy_for_app(
                        &storage,
                        &at,
                        &files.opened_copies,
                        confirmed,
                        dont_ask_again,
                    )
                    .await?
                }
                Route::Plain => download_to_open(&storage, &files, &path).await?,
            },
            Place::Device => device_path(&files, &source, &path, Want::Read)?,
        };
        crate::files::open_with::open_copy(&app, &real, with_app.as_deref()).map_err(|()| {
            log::warn!(
                "files: the system could not open {}",
                Redacted(&real.to_string_lossy())
            );
            FilesError::new(FilesErrorCode::Unsupported, "no app for this file")
        })
    }
}

/// The icon of an app of `files_open_apps` as a `data:` URL; none when it has none.
#[tauri::command]
pub async fn files_open_app_icon(id: String) -> Option<String> {
    #[cfg(desktop)]
    {
        tokio::task::spawn_blocking(move || crate::files::open_with::icon_of(&id))
            .await
            .ok()
            .flatten()
    }
    #[cfg(mobile)]
    {
        let _ = id;
        None
    }
}

/// The apps that can open a file, the best matches for its type first ("Öffnen mit").
#[tauri::command]
pub async fn files_open_apps(path: String) -> Vec<crate::files::open_with::OpenApp> {
    #[cfg(desktop)]
    {
        let name = path.rsplit(['/', '\\']).next().unwrap_or("").to_string();
        tokio::task::spawn_blocking(move || crate::files::open_with::apps_for(&name))
            .await
            .unwrap_or_default()
    }
    #[cfg(mobile)]
    {
        let _ = path;
        Vec::new()
    }
}

/// A file of an ordinary folder of a storage, downloaded into haex-vault's cache so the system's app
/// can open it (FR-014; the copy stays until the cache is cleared).
#[cfg(desktop)]
async fn download_to_open(
    storage: &StorageFiles,
    files: &FilesState,
    path: &str,
) -> Result<std::path::PathBuf, FilesError> {
    let entry = storage.stat(path).await?;
    if entry.kind != EntryKind::File {
        return Err(FilesError::invalid_path("not a file"));
    }
    let folder = files
        .thumbnails
        .parent()
        .unwrap_or(&files.thumbnails)
        .join("files-opened")
        .join(uuid::Uuid::new_v4().to_string());
    // A listing of another device or a shared bucket names it: on Windows such a name could be a
    // path that leads out of the folder, so the copy gets a cleaned one.
    let target = folder.join(copy_file_name(&entry.name));
    if let Err(error) = copy_object(storage, path, entry.size.unwrap_or(0), &target).await {
        let _ = tokio::fs::remove_dir_all(&folder).await;
        return Err(error);
    }
    Ok(target)
}

/// Writes the object `path` of `storage` (`size` bytes) to the file `target`, making its folder. A
/// failure leaves what was written: the caller removes it, it knows what it owns (a folder of its
/// own, or only the file).
pub(super) async fn copy_object(
    storage: &StorageFiles,
    path: &str,
    size: u64,
    target: &std::path::Path,
) -> Result<(), FilesError> {
    let mut reader = storage
        .store()
        .get_range(
            storage.access(),
            &object_key(path)?,
            0,
            size,
            tokio::time::Instant::now() + std::time::Duration::from_secs(60),
        )
        .await
        .map_err(storage_error)?;
    let written = async {
        if let Some(folder) = target.parent() {
            tokio::fs::create_dir_all(folder).await?;
        }
        let mut file = tokio::fs::File::create(target).await?;
        let copied = tokio::io::copy(&mut reader, &mut file).await?;
        if copied != size {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "storage object shorter than its recorded size",
            ));
        }
        Ok::<(), std::io::Error>(())
    }
    .await;
    written.map_err(|_| storage_error(crate::remote_storage::StorageError::Network))
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
