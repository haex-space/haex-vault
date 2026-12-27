//! Encrypted folders inside an ordinary folder an agent acts on: copying, moving, renaming or
//! deleting the folder above them reaches their contents, so each needs its own grant.

use std::path::{Path, PathBuf};

use tokio_util::sync::CancellationToken;

use super::env::AgentEnv;
use super::exec::FilesAgent;
use super::folders::not_granted;
use super::reach::{blocking, files_error, DEVICE_NAME};
use crate::chat::tools::native_action::NativeError;
use crate::files::access::Want;
use crate::files::browser_commands::StorageSource;
use crate::files::encrypted::format::is_folder_prefix;
use crate::files::encrypted::route::{located_at, route, Route};
use crate::files::storage_source::{folder_prefix, StorageFiles};
use crate::files::transfer::encrypted_below;
use crate::files::FilesError;

fn is_encrypted_folder(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_folder_prefix)
}

/// The encrypted folders on this device that `path` lies in, is, or holds.
fn encrypted_at(path: &Path) -> Vec<PathBuf> {
    let above = path
        .ancestors()
        .skip(1)
        .filter(|path| is_encrypted_folder(path))
        .map(Path::to_path_buf);
    let below = walkdir::WalkDir::new(path)
        .follow_links(false)
        // A link is renamed, moved or deleted itself, not what it points to.
        .follow_root_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_dir() && is_encrypted_folder(entry.path()))
        .map(walkdir::DirEntry::into_path);
    above.chain(below).collect()
}

/// The folders at `target` that moving `source` there with "replace" removes. Two folders merge, so
/// only what their children replace counts; an encrypted folder never merges.
pub(super) fn replaced_folders(source: &Path, target: &Path) -> Vec<PathBuf> {
    let is_dir = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
    if !is_dir(target) {
        return Vec::new();
    }
    if !is_dir(source) || is_encrypted_folder(target) {
        return vec![target.to_path_buf()];
    }
    let Ok(children) = std::fs::read_dir(source) else {
        return vec![target.to_path_buf()];
    };
    children
        .filter_map(Result::ok)
        .flat_map(|child| replaced_folders(&child.path(), &target.join(child.file_name())))
        .collect()
}

/// Whether `path` of a storage leads into an encrypted folder or holds one.
pub(super) async fn holds_encrypted(files: &StorageFiles, path: &str) -> Result<bool, FilesError> {
    if let Route::Encrypted(_) = route(files, path).await? {
        return Ok(true);
    }
    Ok(!encrypted_below(files, path).await?.is_empty())
}

impl<E: AgentEnv> FilesAgent<E> {
    /// Refuses unless the agent may `want` every encrypted folder below `path` of `storage`. A
    /// path into an encrypted folder was settled by [`Self::storage_at`] already.
    pub(super) async fn gate_below(
        &self,
        storage: &StorageSource,
        files: &StorageFiles,
        path: &str,
        want: Want,
        cancel: &CancellationToken,
    ) -> Result<(), NativeError> {
        if let Route::Encrypted(_) = route(files, path).await.map_err(files_error)? {
            return Ok(());
        }
        for prefix in encrypted_below(files, path).await.map_err(files_error)? {
            let at = located_at(files, &prefix).await.map_err(files_error)?;
            self.gate(storage, files, &at.root, false, want, cancel)
                .await
                .map_err(|_| not_granted())?;
        }
        Ok(())
    }

    /// Refuses unless the agent may write every encrypted folder that moving, renaming or deleting
    /// the device paths `sources` would take along.
    pub(super) async fn gate_device_below(
        &self,
        sources: &[PathBuf],
        cancel: &CancellationToken,
    ) -> Result<(), NativeError> {
        for source in sources {
            let Some(root) = self.env.device_root(source) else {
                continue;
            };
            let path = source.clone();
            let folders = blocking(move || Ok(encrypted_at(&path))).await?;
            if folders.is_empty() {
                continue;
            }
            let files = self
                .env
                .open_storage(&root.storage_id)
                .await
                .map_err(files_error)?;
            let storage = StorageSource {
                id: root.storage_id.clone(),
                name: DEVICE_NAME.to_owned(),
            };
            for folder in folders {
                let prefix = folder_prefix(&root.view_of(&folder)).map_err(files_error)?;
                let at = located_at(&files, &prefix).await.map_err(files_error)?;
                self.gate(&storage, &files, &at.root, false, Want::Write, cancel)
                    .await
                    .map_err(|_| not_granted())?;
            }
        }
        Ok(())
    }
}
