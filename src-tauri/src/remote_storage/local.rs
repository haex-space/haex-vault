//! A folder on this device behind the one storage seam (spec 048 US7, research R15): a key is a
//! path below the root in `Location.bucket`, folders are real folders as on WebDAV and SFTP, and a
//! file is written to a temporary file next to its name and moved onto it, so nothing half stays
//! under the name (FR-047). It is chosen as [`Protocol::Local`], which no storage is ever saved
//! with; encrypted folders on the device are its only user.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use async_trait::async_trait;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::time::Instant;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::locks::lock_or_recover;

use super::local_fs::{
    append, error_of, etag_of, http_date_of, make_parent, part_of, read_entries, resolve,
    resolve_below, settle, settle_if_absent, write_whole,
};
use super::tree;
use super::{
    Access, Addressing, Credentials, DirListing, EndpointScope, Location, ObjectHead, ObjectInfo,
    ObjectStore, PasswordCredentials, Protocol, ProviderKind, StorageError,
};

/// What a call needs to reach the folder `root` (absolute) on this device; it needs no
/// credentials, so they are empty.
pub fn access_of(root: &Path) -> Access {
    Access {
        location: Location {
            protocol: Protocol::Local,
            provider_kind: ProviderKind::Other,
            endpoint: String::new(),
            endpoint_scope: EndpointScope::Local,
            region: String::new(),
            addressing: Addressing::Path,
            bucket: root.to_string_lossy().into_owned(),
            host_key: None,
        },
        credentials: Credentials::Password(PasswordCredentials {
            username: String::new(),
            password: Zeroizing::new(String::new()),
        }),
    }
}

/// The local implementation of [`ObjectStore`].
#[derive(Default)]
pub struct LocalStore {
    /// The temporary file and accepted parts of each running upload, by its id.
    uploads: Mutex<HashMap<String, (PathBuf, HashSet<u16>)>>,
}

impl LocalStore {
    /// A store without running uploads.
    pub fn new() -> Self {
        Self::default()
    }

    /// Finishes an upload only if the target is still absent; the final link cannot replace a
    /// target created after the caller's check.
    pub async fn finish_upload_if_absent(
        &self,
        access: &Access,
        key: &str,
        upload_id: &str,
        deadline: Instant,
    ) -> Result<(), StorageError> {
        let (part, _) = self
            .uploads
            .lock()
            .expect("uploads")
            .remove(upload_id)
            .ok_or(StorageError::NotFound)?;
        let (root, key) = (root(access), key.to_owned());
        blocking(deadline, move || {
            let path = match resolve_below(&root, &key) {
                Ok(path) => path,
                Err(error) => {
                    let _ = fs::remove_file(&part);
                    return Err(error);
                }
            };
            settle_if_absent(&part, &path)
        })
        .await
    }
}

/// The root of `access`.
fn root(access: &Access) -> PathBuf {
    PathBuf::from(&access.location.bucket)
}

/// Runs the file system work `work` off the async threads, until `deadline`.
async fn blocking<T, F>(deadline: Instant, work: F) -> Result<T, StorageError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, StorageError> + Send + 'static,
{
    tokio::time::timeout_at(deadline, tokio::task::spawn_blocking(work))
        .await
        .map_err(|_| StorageError::TimedOut)?
        .map_err(|_| StorageError::Network)?
}

#[async_trait]
impl ObjectStore for LocalStore {
    /// A file through a temporary file; a key ending in `/` creates the folder.
    async fn put(
        &self,
        access: &Access,
        key: &str,
        body: Vec<u8>,
        deadline: Instant,
    ) -> Result<(), StorageError> {
        let (root, key) = (root(access), key.to_owned());
        blocking(deadline, move || {
            let path = resolve_below(&root, &key)?;
            if key.ends_with('/') {
                fs::create_dir_all(&path).map_err(error_of)
            } else {
                write_whole(&path, &body)
            }
        })
        .await
    }

    async fn get(
        &self,
        access: &Access,
        key: &str,
        max_bytes: usize,
        deadline: Instant,
    ) -> Result<Vec<u8>, StorageError> {
        let (root, key) = (root(access), key.to_owned());
        blocking(deadline, move || {
            let path = resolve(&root, &key)?;
            let meta = fs::metadata(&path).map_err(error_of)?;
            if usize::try_from(meta.len()).map_or(true, |len| len > max_bytes) {
                return Err(StorageError::TooLarge);
            }
            fs::read(&path).map_err(error_of)
        })
        .await
    }

    async fn list(
        &self,
        access: &Access,
        prefix: &str,
        max: usize,
        deadline: Instant,
    ) -> Result<Vec<ObjectInfo>, StorageError> {
        let base = root(access);
        let (found, _) = tree::list(
            prefix,
            max,
            crate::passwords::clock::unix_millis(std::time::SystemTime::now()),
            |dir| {
                let base = base.clone();
                async move {
                    // Only a folder that is not there counts as empty, not a root that is not.
                    let read = blocking(deadline, move || {
                        let path = resolve(&base, &dir)?;
                        Ok(read_entries(&path))
                    });
                    match read.await? {
                        // A prefix may name no folder at all, as on S3.
                        Err(StorageError::NotFound) => Ok(Vec::new()),
                        other => other,
                    }
                }
            },
        )
        .await?;
        Ok(found)
    }

    /// Deletes a file; a key ending in `/` removes the folder only when it is empty, as deleting a
    /// folder marker leaves the objects under it on S3. A missing file is no error.
    async fn delete(
        &self,
        access: &Access,
        key: &str,
        deadline: Instant,
    ) -> Result<(), StorageError> {
        let (root, key) = (root(access), key.to_owned());
        blocking(deadline, move || {
            let path = resolve_below(&root, &key)?;
            let removed = if key.ends_with('/') {
                fs::remove_dir(&path)
            } else {
                fs::remove_file(&path)
            };
            match removed {
                Err(error)
                    if !matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                    ) =>
                {
                    Err(error_of(error))
                }
                _ => Ok(()),
            }
        })
        .await
    }

    async fn head(
        &self,
        access: &Access,
        key: &str,
        deadline: Instant,
    ) -> Result<ObjectHead, StorageError> {
        let (root, key) = (root(access), key.to_owned());
        blocking(deadline, move || {
            let path = resolve(&root, &key)?;
            let meta = fs::metadata(&path).map_err(error_of)?;
            Ok(ObjectHead {
                size: if meta.is_dir() { 0 } else { meta.len() },
                last_modified: http_date_of(&meta),
                etag: Some(etag_of(&meta)),
            })
        })
        .await
    }

    async fn get_range(
        &self,
        access: &Access,
        key: &str,
        start: u64,
        len: u64,
        deadline: Instant,
    ) -> Result<Box<dyn tokio::io::AsyncRead + Send + Unpin>, StorageError> {
        let (root, key) = (root(access), key.to_owned());
        let path = blocking(deadline, move || resolve(&root, &key)).await?;
        let opened = async {
            let mut file = tokio::fs::File::open(&path).await.map_err(error_of)?;
            file.seek(SeekFrom::Start(start)).await.map_err(error_of)?;
            Ok::<_, StorageError>(file)
        };
        let file = tokio::time::timeout_at(deadline, opened)
            .await
            .map_err(|_| StorageError::TimedOut)??;
        Ok(Box::new(file.take(len)))
    }

    async fn list_dir(
        &self,
        access: &Access,
        prefix: &str,
        max: usize,
        deadline: Instant,
    ) -> Result<DirListing, StorageError> {
        let (root, key) = (root(access), prefix.to_owned());
        let entries = blocking(deadline, move || read_entries(&resolve(&root, &key)?)).await?;
        if entries.len() > max {
            return Err(StorageError::TooLarge);
        }
        let mut listing = DirListing::default();
        for entry in entries {
            if entry.is_dir {
                listing.prefixes.push(format!("{prefix}{}/", entry.name));
            } else {
                listing.objects.push(ObjectInfo {
                    key: format!("{prefix}{}", entry.name),
                    size: entry.size,
                    last_modified: entry.modified,
                    etag: entry.etag,
                });
            }
        }
        listing.prefixes.sort();
        listing.objects.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(listing)
    }

    /// Copies through a temporary file next to `to`.
    async fn copy(
        &self,
        access: &Access,
        from: &str,
        to: &str,
        deadline: Instant,
    ) -> Result<(), StorageError> {
        let (root, from, to) = (root(access), from.to_owned(), to.to_owned());
        blocking(deadline, move || {
            let from = resolve(&root, &from)?;
            let to = resolve_below(&root, &to)?;
            make_parent(&to)?;
            let part = part_of(&to);
            if let Err(error) = fs::copy(&from, &part) {
                let _ = fs::remove_file(&part);
                return Err(error_of(error));
            }
            settle(&part, &to)
        })
        .await
    }

    /// A local copy never streams through haex-vault.
    fn copies_on_provider(&self, _access: &Access) -> bool {
        true
    }

    async fn rename_tree(
        &self,
        access: &Access,
        from: &str,
        to: &str,
        deadline: Instant,
    ) -> Result<(), StorageError> {
        let (root, from, to) = (root(access), from.to_owned(), to.to_owned());
        blocking(deadline, move || {
            let from = resolve_below(&root, &from)?;
            let to = resolve_below(&root, &to)?;
            make_parent(&to)?;
            fs::rename(&from, &to).map_err(error_of)
        })
        .await
    }

    /// Removes the folder or file `prefix`; a missing one is no error.
    async fn remove_tree(
        &self,
        access: &Access,
        prefix: &str,
        deadline: Instant,
    ) -> Result<(), StorageError> {
        let (root, prefix) = (root(access), prefix.to_owned());
        blocking(deadline, move || {
            let path = resolve_below(&root, &prefix)?;
            let removed = match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() => fs::remove_dir_all(&path),
                Ok(_) => fs::remove_file(&path),
                Err(error) => Err(error),
            };
            match removed {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error_of(error)),
                _ => Ok(()),
            }
        })
        .await
    }

    /// An upload is a temporary file next to `key` that each part is appended to.
    async fn begin_upload(
        &self,
        access: &Access,
        key: &str,
        deadline: Instant,
    ) -> Result<String, StorageError> {
        let (root, key) = (root(access), key.to_owned());
        let part = blocking(deadline, move || {
            let path = resolve_below(&root, &key)?;
            make_parent(&path)?;
            let part = part_of(&path);
            fs::File::create(&part).map_err(error_of)?;
            Ok(part)
        })
        .await?;
        let id = Uuid::new_v4().to_string();
        self.uploads
            .lock()
            .expect("uploads")
            .insert(id.clone(), (part, HashSet::new()));
        Ok(id)
    }

    /// Appends a part (in order); the mark is its number.
    async fn upload_part(
        &self,
        _access: &Access,
        _key: &str,
        upload_id: &str,
        number: u16,
        body: Vec<u8>,
        deadline: Instant,
    ) -> Result<String, StorageError> {
        let part = {
            let mut uploads = lock_or_recover(&self.uploads);
            let (part, parts) = uploads.get_mut(upload_id).ok_or(StorageError::NotFound)?;
            if !parts.insert(number) {
                return Ok(number.to_string());
            }
            part.clone()
        };
        if let Err(error) = blocking(deadline, move || append(&part, &body)).await {
            if !matches!(error, StorageError::TimedOut) {
                if let Some((_, parts)) = lock_or_recover(&self.uploads).get_mut(upload_id) {
                    parts.remove(&number);
                }
            }
            return Err(error);
        }
        Ok(number.to_string())
    }

    async fn finish_upload(
        &self,
        access: &Access,
        key: &str,
        upload_id: &str,
        _marks: &[String],
        deadline: Instant,
    ) -> Result<(), StorageError> {
        let (part, _) = self
            .uploads
            .lock()
            .expect("uploads")
            .remove(upload_id)
            .ok_or(StorageError::NotFound)?;
        let (root, key) = (root(access), key.to_owned());
        let resolved = blocking(deadline, move || resolve_below(&root, &key)).await;
        // Do not start the rename after the deadline has already passed. Otherwise the timeout
        // can win while the blocking rename creates the final object, leaving cleanup to race
        // with the caller's next operation.
        let path = match resolved {
            Ok(path) if Instant::now() < deadline => path,
            failed => {
                let _ = tokio::task::spawn_blocking(move || fs::remove_file(part)).await;
                return Err(failed.err().unwrap_or(StorageError::TimedOut));
            }
        };
        let cleanup = path.clone();
        let work = tokio::task::spawn_blocking(move || settle(&part, &path));
        let (result_tx, result_rx) = tokio::sync::oneshot::channel();
        let (accept_tx, accept_rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let result = match work.await {
                Ok(result) => result,
                Err(_) => Err(StorageError::Network),
            };
            let succeeded = result.is_ok();
            let _ = result_tx.send(result);
            // Keep the object only when the caller receives the successful result and accepts
            // ownership. Timeout or cancellation closes this channel; cleanup waits for the
            // blocking rename to settle so it cannot recreate the object afterward.
            let accepted = succeeded && matches!(accept_rx.await, Ok(true));
            if !accepted {
                let _ = tokio::task::spawn_blocking(move || fs::remove_file(cleanup)).await;
            }
        });

        match tokio::time::timeout_at(deadline, result_rx).await {
            Ok(Ok(Ok(()))) => {
                let _ = accept_tx.send(true);
                Ok(())
            }
            Ok(Ok(Err(error))) => Err(error),
            Ok(Err(_)) => Err(StorageError::Network),
            Err(_) => Err(StorageError::TimedOut),
        }
    }

    async fn abort_upload(
        &self,
        _access: &Access,
        _key: &str,
        upload_id: &str,
        deadline: Instant,
    ) -> Result<(), StorageError> {
        let part = self
            .uploads
            .lock()
            .expect("uploads")
            .remove(upload_id)
            .map(|(part, _)| part);
        match part {
            Some(part) => {
                blocking(deadline, move || match fs::remove_file(&part) {
                    Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                        Err(error_of(error))
                    }
                    _ => Ok(()),
                })
                .await
            }
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
