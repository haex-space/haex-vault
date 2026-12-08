//! Writing a file into an encrypted folder as its plaintext arrives: the sealed parts sent on the way and the sidecar written at the end.

use super::super::format::Id;
use super::super::new_id;
use super::super::route::Located;
use super::{place, soon, target, SealedParts, Target};
use crate::files::storage_source::{storage_error, StorageFiles};
use crate::files::transfer::remote::PART;
use crate::files::{FilesError, FilesErrorCode};
use std::sync::Arc;

/// A file written into an encrypted folder as its plaintext comes in: [`Self::push`] seals it into
/// parts of [`PART`] bytes and sends each full one, [`Self::commit`] sends the rest and writes the
/// sidecar. Only a few parts are in memory, never the file. Nothing shows before `commit` (FR-016),
/// so a caller that checks the plaintext at the end (a download) commits only after the check; after
/// any error it must call [`Self::abort`], which leaves no content object behind.
pub struct PutStream<'a> {
    pub(super) files: &'a StorageFiles,
    pub(super) runtime: tokio::runtime::Handle,
    pub(super) target: Option<Target>,
    pub(super) oid: Id,
    pub(super) key: String,
    pub(super) parts: Option<SealedParts>,
    /// The id of the upload in parts and the mark of every part sent, once the first one went.
    pub(super) upload: Option<(String, Vec<String>)>,
    /// The completed content object stays owned until its sidecar is written.
    pub(super) cleanup_object: bool,
}

impl<'a> PutStream<'a> {
    /// Prepares the file at `at` like [`super::put_file`] does. Missing parent folders may be created and
    /// remain if this writer is aborted; the file itself is not published until [`Self::commit`].
    pub async fn begin(files: &'a StorageFiles, at: &Located) -> Result<Self, FilesError> {
        let target = target(files, at).await?;
        let oid = new_id();
        let key = target.folder.content_key(&oid);
        Ok(Self {
            files,
            runtime: tokio::runtime::Handle::current(),
            target: Some(target),
            oid,
            key,
            parts: Some(SealedParts::fresh(PART)),
            upload: None,
            cleanup_object: false,
        })
    }

    /// Takes the next plaintext and sends the parts it filled.
    pub async fn push(&mut self, data: &[u8]) -> Result<(), FilesError> {
        let full = self
            .parts
            .as_mut()
            .map(|parts| parts.push(data))
            .unwrap_or_default();
        for body in full {
            self.send_part(body).await?;
        }
        Ok(())
    }

    /// Sends the last part, joins the parts and writes the sidecar: the file shows now.
    pub async fn commit(mut self) -> Result<(), FilesError> {
        let Some(parts) = self.parts.take() else {
            return Err(FilesError::invalid_path("the file was written already"));
        };
        let (last, sealed) = parts.finish();
        if let Err(error) = self.join(last).await {
            self.abort().await;
            return Err(error);
        }
        self.cleanup_object = true;
        // The multipart upload is complete; dropping this writer must not try to abort it.
        self.upload.take();
        let target = self
            .target
            .take()
            .ok_or_else(|| FilesError::invalid_path("the file was written already"))?;
        place(
            self.files,
            target,
            self.oid,
            &self.key,
            sealed,
            &mut self.cleanup_object,
        )
        .await
    }

    /// Drops what was sent: no part stays at the storage.
    pub async fn abort(mut self) {
        if let Some((id, _)) = self.upload.take() {
            let _ = self
                .files
                .store()
                .abort_upload(self.files.access(), &self.key, &id, soon())
                .await;
        }
    }

    pub(super) async fn join(&mut self, last: Vec<u8>) -> Result<(), FilesError> {
        let (store, access) = (self.files.store(), self.files.access());
        if self.upload.is_none() {
            // The whole object fits one part: one request.
            return store
                .put(access, &self.key, last, soon())
                .await
                .map_err(storage_error);
        }
        if !last.is_empty() {
            self.send_part(last).await?;
        }
        let (id, marks) = self.upload.as_ref().expect("the upload started");
        store
            .finish_upload(access, &self.key, id, marks, soon())
            .await
            .map_err(storage_error)
    }

    pub(super) async fn send_part(&mut self, body: Vec<u8>) -> Result<(), FilesError> {
        let (store, access) = (self.files.store(), self.files.access());
        if self.upload.is_none() {
            let id = store
                .begin_upload(access, &self.key, soon())
                .await
                .map_err(storage_error)?;
            self.upload = Some((id, Vec::new()));
        }
        let (id, marks) = self.upload.as_mut().expect("the upload started");
        let number = u16::try_from(marks.len() + 1)
            .map_err(|_| FilesError::new(FilesErrorCode::TooLarge, "too many parts"))?;
        let mark = store
            .upload_part(access, &self.key, id, number, body, soon())
            .await
            .map_err(storage_error)?;
        marks.push(mark);
        Ok(())
    }
}

impl Drop for PutStream<'_> {
    fn drop(&mut self) {
        let upload_id = self.upload.take().map(|(id, _)| id);
        if upload_id.is_none() && !self.cleanup_object {
            return;
        }
        // `Drop` cannot await. Schedule the provider cleanup so a cancelled download or caller
        // future does not leave a multipart upload open or a completed object without a sidecar.
        let store = Arc::clone(self.files.store());
        let access = self.files.access().clone();
        let key = self.key.clone();
        let cleanup_object = self.cleanup_object;
        self.runtime.spawn(async move {
            if let Some(id) = upload_id {
                let _ = store.abort_upload(&access, &key, &id, soon()).await;
            }
            if cleanup_object {
                let _ = store.delete(&access, &key, soon()).await;
            }
        });
    }
}
