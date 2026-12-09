//! A storage of spec 038 as a source of the file browser (spec 044 US5, FR-034, FR-038). The window
//! sees a storage like a device: paths start with `/`, `/Fotos/2026` is the prefix `Fotos/2026/`
//! and `/Fotos/a.jpg` the key `Fotos/a.jpg`; only this module knows keys. S3 has no folders: a
//! folder is a prefix, kept even when empty by a marker object named like the prefix. Renaming
//! copies on the provider and deletes; a folder's objects are renamed or deleted one by one.
//! Errors say what kind of failure it was, never the endpoint, a key of the connection or the
//! provider's text (FR-038).

use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::time::Instant;

use crate::files::encrypted::route::{self, decorate, route, Route};
use crate::files::encrypted::{ops, Scope};
pub use crate::files::storage_time::{parse_http_date_ms, parse_iso_ms};
use crate::files::{Entry, FilesError, FilesErrorCode};
use crate::remote_storage::{Access, ObjectStore, StorageError};

mod keys;
mod mutations;

pub(crate) use keys::parts;
pub use keys::{check_storage_name, folder_prefix, object_key, path_of};
use keys::{file_entry, folder_entry};

/// How long one call to the provider may take.
const CALL: Duration = Duration::from_secs(30);

/// How long a copy may take (the provider copies up to 5 GB).
const COPY: Duration = Duration::from_secs(10 * 60);

/// The most entries of one level, and of objects under a folder that is renamed or deleted.
const MAX_ENTRIES: usize = 100_000;

/// How many keys an error about leftovers names.
const NAMED_LEFTOVERS: usize = 5;

/// The error of a provider's failure (FR-038: no text of the provider).
pub fn storage_error(error: StorageError) -> FilesError {
    match error {
        StorageError::NotFound => FilesError::new(FilesErrorCode::NotFound, "not found"),
        StorageError::AccessDenied => FilesError::new(
            FilesErrorCode::Credentials,
            "the storage refused the credentials",
        ),
        StorageError::MissingRight => FilesError::new(
            FilesErrorCode::NoAccess,
            "the credentials lack the right for this",
        ),
        StorageError::Network | StorageError::TimedOut | StorageError::Protocol => {
            FilesError::new(FilesErrorCode::Unreachable, "the storage is not reachable")
        }
        StorageError::HostKeyChanged | StorageError::HostKeyUnknown => FilesError::new(
            FilesErrorCode::HostKey,
            "the server's host key is not the confirmed one",
        ),
        StorageError::TooLarge => FilesError::new(FilesErrorCode::TooLarge, "too many entries"),
        StorageError::QuotaExceeded => {
            FilesError::new(FilesErrorCode::NoSpace, "the storage is full")
        }
        StorageError::Unsupported => {
            FilesError::new(FilesErrorCode::Unsupported, "the storage cannot do this")
        }
        StorageError::Conflict => FilesError::new(
            FilesErrorCode::Conflict,
            "the file changed since it was last seen",
        ),
    }
}

fn soon() -> Instant {
    Instant::now() + CALL
}

/// The most keys one flat listing holds; a storage with more is walked folder by folder.
const MAX_FLAT: usize = 200_000;

/// What a flat listing found below a folder, by path relative to it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct FlatTree {
    pub folders: std::collections::BTreeSet<String>,
    /// Size and modified time (ms) of each file.
    pub files: std::collections::BTreeMap<String, (u64, i64)>,
}

/// The files of one storage. With a [`Scope`] (the window) paths go through encrypted folders by
/// their decrypted names (spec 048, [`route`]); without one such paths are refused. On a server
/// with real folders (WebDAV, SFTP; spec 050) finding, renaming and deleting an entry go their own
/// way (`storage_source_tree.rs`).
pub struct StorageFiles {
    store: Arc<dyn ObjectStore>,
    access: Access,
    scope: Option<Scope>,
}

impl StorageFiles {
    pub fn new(store: Arc<dyn ObjectStore>, access: Access) -> Self {
        Self {
            store,
            access,
            scope: None,
        }
    }

    pub fn with_scope(self, scope: Scope) -> Self {
        Self {
            scope: Some(scope),
            ..self
        }
    }

    pub fn scope(&self) -> Option<&Scope> {
        self.scope.as_ref()
    }

    pub fn store(&self) -> &Arc<dyn ObjectStore> {
        &self.store
    }

    pub fn access(&self) -> &Access {
        &self.access
    }

    /// Every entry of the folder `path`, unsorted (the window sorts).
    pub async fn list(&self, path: &str) -> Result<Vec<Entry>, FilesError> {
        if let Route::Encrypted(at) = route(self, path).await? {
            return ops::list(self, &at).await;
        }
        let prefix = folder_prefix(path)?;
        let listing = self
            .store
            .list_dir(&self.access, &prefix, MAX_ENTRIES, soon())
            .await
            .map_err(storage_error)?;
        let heads = match &self.scope {
            Some(scope) => decorate(self, scope, &prefix, &listing).await?,
            None => Vec::new(),
        };
        let folders = listing
            .prefixes
            .iter()
            .filter(|sub| !heads.iter().any(|head| head.prefix == **sub))
            .map(|prefix| folder_entry(prefix))
            .chain(heads.iter().map(|head| route::folder_entry(head, path)));
        let files = listing.objects.iter().map(|object| {
            file_entry(
                &object.key,
                object.size,
                parse_iso_ms(&object.last_modified),
            )
        });
        Ok(folders.chain(files).collect())
    }

    /// Everything below `path` in as few requests as the protocol allows: on S3 one request per
    /// page of keys instead of one per folder. `None` when the shortcut does not apply (another
    /// protocol, a path or a key through an encrypted folder, an odd key, more keys than
    /// [`MAX_FLAT`]); the caller then walks the folders.
    pub async fn list_flat(&self, path: &str) -> Result<Option<FlatTree>, FilesError> {
        if self.access.location.is_tree() {
            return Ok(None);
        }
        if let Route::Encrypted(_) = route(self, path).await? {
            return Ok(None);
        }
        let prefix = folder_prefix(path)?;
        let objects = match self
            .store
            .list(&self.access, &prefix, MAX_FLAT, soon())
            .await
        {
            Ok(objects) => objects,
            Err(StorageError::TooLarge) => return Ok(None),
            Err(error) => return Err(storage_error(error)),
        };
        let mut tree = FlatTree::default();
        for object in objects {
            let Some(rel) = object.key.strip_prefix(prefix.as_str()) else {
                continue;
            };
            if rel.is_empty() {
                continue;
            }
            let marker = rel.ends_with('/');
            let names: Vec<&str> = rel.trim_end_matches('/').split('/').collect();
            if names.iter().any(|name| {
                name.is_empty() || crate::files::encrypted::format::is_folder_prefix(name)
            }) {
                return Ok(None);
            }
            let folders = if marker { names.len() } else { names.len() - 1 };
            for depth in 1..=folders {
                tree.folders.insert(names[..depth].join("/"));
            }
            if !marker {
                tree.files.insert(
                    names.join("/"),
                    (
                        object.size,
                        parse_iso_ms(&object.last_modified).unwrap_or(0),
                    ),
                );
            }
        }
        Ok(Some(tree))
    }

    /// Whether anything lies under `prefix` (a folder exists as long as it has a marker or
    /// objects).
    async fn has_prefix(&self, prefix: &str) -> Result<bool, FilesError> {
        match self.store.list(&self.access, prefix, 1, soon()).await {
            Ok(objects) => Ok(!objects.is_empty()),
            Err(StorageError::TooLarge) => Ok(true),
            Err(error) => Err(storage_error(error)),
        }
    }

    /// The entry at `path`: a file when its key exists, else a folder when its prefix does.
    pub async fn stat(&self, path: &str) -> Result<Entry, FilesError> {
        if let Route::Encrypted(at) = route(self, path).await? {
            return ops::stat(self, &at).await;
        }
        if self.access.location.is_tree() {
            return self.tree_stat(path).await;
        }
        let prefix = folder_prefix(path)?;
        if prefix.is_empty() {
            return Ok(folder_entry(""));
        }
        let key = object_key(path)?;
        match self.store.head(&self.access, &key, soon()).await {
            Ok(head) => {
                let modified = head.last_modified.as_deref().and_then(parse_http_date_ms);
                return Ok(file_entry(&key, head.size, modified));
            }
            Err(StorageError::NotFound) => {}
            Err(error) => return Err(storage_error(error)),
        }
        if self.has_prefix(&prefix).await? {
            Ok(folder_entry(&prefix))
        } else {
            Err(FilesError::new(FilesErrorCode::NotFound, "not found"))
        }
    }

    /// The first `limit + 1` bytes of the file `path` of `size` bytes (for the text viewer; one
    /// more than `limit` says there is more).
    pub async fn read_start(
        &self,
        path: &str,
        size: u64,
        limit: u64,
    ) -> Result<Vec<u8>, FilesError> {
        if let Route::Encrypted(at) = route(self, path).await? {
            return ops::read_start(self, &at, limit).await;
        }
        let key = object_key(path)?;
        let len = size.min(limit.saturating_add(1));
        let mut reader = self
            .store
            .get_range(&self.access, &key, 0, len, soon())
            .await
            .map_err(storage_error)?;
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| storage_error(StorageError::Network))?;
        Ok(bytes)
    }
}

#[path = "storage_source_tree.rs"]
mod tree;

#[cfg(test)]
#[path = "storage_source_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "storage_source_tree_tests.rs"]
mod tree_tests;
