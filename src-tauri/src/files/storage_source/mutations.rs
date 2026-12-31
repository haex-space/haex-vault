//! The changes a storage source makes: creating folders and files, renaming, moving and deleting objects.

use super::{
    check_storage_name, file_entry, folder_entry, folder_prefix, object_key, path_of, soon,
    storage_error, StorageFiles, COPY, MAX_ENTRIES, NAMED_LEFTOVERS,
};
use crate::files::encrypted::route::{route, Route};
use crate::files::encrypted::{manage, ops};
use crate::files::local::edit::check_name;
use crate::files::{Entry, EntryKind, FilesError, FilesErrorCode};
use crate::remote_storage::ObjectInfo;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

impl StorageFiles {
    /// Whether `path` names a file or a folder already (on a server with real folders also one
    /// whose name differs only in case).
    pub(super) async fn taken(&self, path: &str) -> Result<bool, FilesError> {
        if self.access.location.is_tree() {
            return Ok(self.named_encrypted(path).await? || self.tree_taken(path, None).await?);
        }
        match self.stat(path).await {
            Ok(_) => Ok(true),
            Err(error) if error.code == FilesErrorCode::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
}

impl StorageFiles {
    /// Whether an encrypted folder shows under `path` or a name on the way to it (spec 048): an
    /// ordinary entry written there by its key would be hidden behind that folder.
    pub(crate) async fn named_encrypted(&self, path: &str) -> Result<bool, FilesError> {
        if self.scope().is_none() {
            return Ok(false);
        }
        match route(self, path).await {
            Ok(route) => Ok(matches!(route, Route::Encrypted(_))),
            // A level of a server with real folders that is not there yet holds none.
            Err(error) if error.code == FilesErrorCode::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
}

impl StorageFiles {
    /// [`StorageFiles::stat`] of an ordinary entry that is about to be renamed, moved, copied or
    /// deleted. On an object store a file and a folder may share one path, which then does not say
    /// which of the two was meant.
    pub(crate) async fn stat_one(&self, path: &str) -> Result<Entry, FilesError> {
        let entry = self.stat(path).await?;
        if entry.kind == EntryKind::File
            && !self.access.location.is_tree()
            && self.has_prefix(&folder_prefix(path)?).await?
        {
            return Err(FilesError::new(
                FilesErrorCode::Ambiguous,
                "a file and a folder share this name",
            ));
        }
        Ok(entry)
    }
}

impl StorageFiles {
    /// Creates the folder `name` in `folder` (its marker object).
    pub async fn create_folder(&self, folder: &str, name: &str) -> Result<Entry, FilesError> {
        if let Route::Encrypted(at) = route(self, folder).await? {
            return ops::create_folder(self, &at, check_name(name)?).await;
        }
        check_storage_name(name)?;
        let prefix = format!("{}{name}/", folder_prefix(folder)?);
        if self.taken(&path_of(&prefix)).await? {
            return Err(FilesError::new(FilesErrorCode::Exists, "the name is taken"));
        }
        self.store
            .put(&self.access, &prefix, Vec::new(), soon())
            .await
            .map_err(storage_error)?;
        Ok(folder_entry(&prefix))
    }
}

impl StorageFiles {
    /// Creates the empty file `name` in `folder`.
    pub async fn create_file(&self, folder: &str, name: &str) -> Result<Entry, FilesError> {
        if let Route::Encrypted(at) = route(self, folder).await? {
            return crate::files::encrypted::transfer::create_file(self, &at, check_name(name)?)
                .await;
        }
        check_storage_name(name)?;
        let key = format!("{}{name}", folder_prefix(folder)?);
        if self.taken(&path_of(&key)).await? {
            return Err(FilesError::new(FilesErrorCode::Exists, "the name is taken"));
        }
        self.store
            .put(&self.access, &key, Vec::new(), soon())
            .await
            .map_err(storage_error)?;
        Ok(file_entry(&key, 0, None))
    }
}

impl StorageFiles {
    /// Every object under `prefix`, the marker included.
    pub(super) async fn objects_under(&self, prefix: &str) -> Result<Vec<ObjectInfo>, FilesError> {
        self.store
            .list(&self.access, prefix, MAX_ENTRIES, soon())
            .await
            .map_err(storage_error)
    }
}

impl StorageFiles {
    /// Renames the entry `path` in its folder: a file is copied on the provider and deleted, a
    /// folder object by object.
    pub async fn rename(&self, path: &str, new_name: &str) -> Result<Entry, FilesError> {
        if let Route::Encrypted(at) = route(self, path).await? {
            return manage::rename(self, &at, check_name(new_name)?).await;
        }
        check_storage_name(new_name)?;
        self.rename_plain(path, new_name).await
    }

    /// Gives the entry `path` the name it had before, unchecked: it may be older than the rule of
    /// [`check_storage_name`].
    pub(crate) async fn rename_back(
        &self,
        path: &str,
        old_name: &str,
    ) -> Result<Entry, FilesError> {
        if let Route::Encrypted(at) = route(self, path).await? {
            return manage::rename(self, &at, check_name(old_name)?).await;
        }
        self.rename_plain(path, old_name).await
    }

    async fn rename_plain(&self, path: &str, new_name: &str) -> Result<Entry, FilesError> {
        let entry = self.stat_one(path).await?;
        let parent = match path.rfind('/') {
            Some(0) | None => "/",
            Some(slash) => &path[..slash],
        };
        let target = if parent == "/" {
            format!("/{new_name}")
        } else {
            format!("{parent}/{new_name}")
        };
        if target == path {
            return Ok(entry);
        }
        if self.access.location.is_tree() {
            if self.named_encrypted(&target).await?
                || self.tree_taken(&target, Some(&entry.name)).await?
            {
                return Err(FilesError::new(FilesErrorCode::Exists, "the name is taken"));
            }
            return self.tree_rename(&entry, path, &target).await;
        }
        if self.taken(&target).await? {
            return Err(FilesError::new(FilesErrorCode::Exists, "the name is taken"));
        }
        if entry.kind == EntryKind::File {
            let (from, to) = (object_key(path)?, object_key(&target)?);
            self.move_object(&from, &to).await?;
            return self.stat(&target).await;
        }
        let (from, to) = (folder_prefix(path)?, folder_prefix(&target)?);
        for object in self.objects_under(&from).await? {
            let rest = &object.key[from.len()..];
            self.move_object(&object.key, &format!("{to}{rest}"))
                .await?;
        }
        Ok(folder_entry(&to))
    }
}

impl StorageFiles {
    pub(super) async fn move_object(&self, from: &str, to: &str) -> Result<(), FilesError> {
        self.store
            .copy(&self.access, from, to, Instant::now() + COPY)
            .await
            .map_err(storage_error)?;
        self.store
            .delete(&self.access, from, soon())
            .await
            .map_err(storage_error)
    }
}

impl StorageFiles {
    /// Deletes the entry `path` for good (a storage has no trash, FR-023): a folder's objects one
    /// by one, its marker last. `progress` hears how many objects are gone; a failure names what
    /// is left.
    pub async fn delete(
        &self,
        path: &str,
        cancel: &CancellationToken,
        progress: &mut (dyn FnMut(u64) + Send),
    ) -> Result<(), FilesError> {
        if let Route::Encrypted(at) = route(self, path).await? {
            return manage::delete(self, &at, cancel, progress).await;
        }
        let kind = self.stat_one(path).await?.kind;
        if self.access.location.is_tree() {
            return self.tree_delete(path, kind, progress).await;
        }
        if kind == EntryKind::File {
            let key = object_key(path)?;
            self.store
                .delete(&self.access, &key, soon())
                .await
                .map_err(storage_error)?;
            progress(1);
            return Ok(());
        }
        let prefix = folder_prefix(path)?;
        if prefix.is_empty() {
            return Err(FilesError::invalid_path("the root of a storage stays"));
        }
        let mut keys: Vec<String> = self
            .objects_under(&prefix)
            .await?
            .into_iter()
            .map(|object| object.key)
            .collect();
        // The marker last, so a folder stays visible until it is empty; the head of an encrypted
        // folder in it after the folder's other objects (spec 048, format "Löschen des Ordners").
        keys.sort_by_key(|key| (*key == prefix, key.ends_with(".hxef/h")));
        for (done, key) in keys.iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(FilesError::new(
                    FilesErrorCode::Unsupported,
                    "cancelled with objects left",
                ));
            }
            if let Err(error) = self.store.delete(&self.access, key, soon()).await {
                let left = &keys[done..];
                let named: Vec<&str> = left
                    .iter()
                    .take(NAMED_LEFTOVERS)
                    .map(String::as_str)
                    .collect();
                let error = storage_error(error);
                return Err(FilesError::new(
                    error.code,
                    format!(
                        "{} objects are left: {}{}",
                        left.len(),
                        named.join(", "),
                        if left.len() > NAMED_LEFTOVERS {
                            ", …"
                        } else {
                            ""
                        }
                    ),
                ));
            }
            progress(done as u64 + 1);
        }
        Ok(())
    }
}
