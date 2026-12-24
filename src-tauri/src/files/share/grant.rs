//! Sharing one file of this device from the chat (spec 125 research R3): unlike
//! [`super::manage::save`], which sets a share's name and grants as the dialog shows them, this only
//! adds, so a grant given on another device in the meantime stays.

use std::path::Path;

use haex_crdt::CrdtTransaction;

use super::manage::{ensure_sharing_allowed, failed, root_path, served_here, Here};
use super::store::{self, NewFileShare};
use super::{FileShareItemKind, FileShareLevel};
use crate::error::Result;
use crate::files::local::{resolve, OwnPlaces};
use crate::files::{FilesError, FilesErrorCode, SourceRef};
use crate::passwords::clock;

/// A file of this device that can be shared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalFile {
    /// Its path as a share stores it.
    pub path: String,
    pub name: String,
    pub size: u64,
}

/// The file at the absolute `path`: never a folder, and never in haex-vault's own places. Reads the
/// file system, so not on an async thread.
pub fn local_file(own: &OwnPlaces, path: &str) -> std::result::Result<LocalFile, FilesError> {
    let (stored, kind) = root_path(own, &SourceRef::Device, path)?;
    if kind != FileShareItemKind::File {
        return Err(FilesError::new(FilesErrorCode::InvalidPath, "not a file"));
    }
    if super::super::peer::serve::roots::on_device(&stored).is_err() {
        return Err(FilesError::new(
            FilesErrorCode::Unsupported,
            "path cannot be served",
        ));
    }
    let real = resolve(Path::new(path))?;
    let gone = || FilesError::new(FilesErrorCode::NotFound, "not found");
    let metadata = std::fs::metadata(&real).map_err(|_| gone())?;
    if !metadata.is_file() {
        return Err(FilesError::new(
            FilesErrorCode::Unsupported,
            "not a regular file",
        ));
    }
    let name = real
        .file_name()
        .ok_or_else(gone)?
        .to_string_lossy()
        .into_owned();
    Ok(LocalFile {
        path: stored,
        name: if name.trim().is_empty() {
            "file".to_owned()
        } else {
            name
        },
        size: metadata.len(),
    })
}

/// Lets `vault_pubkey` read `file` of this `device`; answers the share's id. An existing share keeps
/// its name and its other grants, and a higher level of the vault stays.
pub fn add_reader(
    tx: &mut CrdtTransaction<'_>,
    device: &str,
    file: &LocalFile,
    vault_pubkey: &str,
    now: &str,
) -> Result<String> {
    let id = match store::share_at(tx, device, &SourceRef::Device, &file.path)? {
        Some(share) if share.item_kind == FileShareItemKind::File => share.id,
        Some(_) => {
            return Err(crate::error::HaexError::InvalidInput {
                reason: "chat.share.notAFile".into(),
            })
        }
        None => store::create_share(
            tx,
            &NewFileShare {
                vault_device_uuid: device,
                source: &SourceRef::Device,
                path: &file.path,
                item_kind: FileShareItemKind::File,
                name: &file.name,
            },
            now,
        )?,
    };
    if store::grant_for(tx, &id, vault_pubkey)?.is_none() {
        store::save_grant(tx, &id, vault_pubkey, FileShareLevel::Read, now)?;
    }
    served_here(tx, device, &id)?;
    Ok(id)
}

/// Takes the access of `vault_pubkey` to `share_id` away, and the share with it when nobody else has
/// access (research R10): one write, so a grant that came in between keeps its share. Only the serving
/// device deletes it: on another device the share stays and shows that the change is still on its way
/// (spec 056 FR-026). A share that is already gone is no failure.
pub async fn end_access(
    here: &Here<'_>,
    share_id: String,
    vault_pubkey: String,
) -> std::result::Result<(), FilesError> {
    ensure_sharing_allowed(here)?;
    let device = here.device.to_owned();
    here.db
        .write(move |tx| {
            let Some(share) = store::get_share(tx, &share_id)? else {
                return Ok(());
            };
            store::delete_grant(tx, &share_id, &vault_pubkey, &clock::now())?;
            if share.vault_device_uuid == device && store::grants_of(tx, &share_id)?.is_empty() {
                store::delete_share(tx, &share_id)?;
            } else {
                served_here(tx, &device, &share_id)?;
            }
            Ok(())
        })
        .await
        .map_err(failed)
}

#[cfg(test)]
#[path = "grant_tests.rs"]
mod tests;
