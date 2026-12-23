//! Sharing one file of this device from the chat (spec 125 research R3): unlike
//! [`super::manage::save`], which sets a share's name and grants as the dialog shows them, this only
//! adds, so a grant given on another device in the meantime stays.

use std::path::Path;

use haex_crdt::CrdtTransaction;

use super::manage::{root_path, served_here};
use super::store::{self, NewFileShare};
use super::{FileShareItemKind, FileShareLevel};
use crate::error::Result;
use crate::files::local::{resolve, OwnPlaces};
use crate::files::{FilesError, FilesErrorCode, SourceRef};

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
            FilesErrorCode::InvalidPath,
            "path cannot be served",
        ));
    }
    let real = resolve(Path::new(path))?;
    let gone = || FilesError::new(FilesErrorCode::NotFound, "not found");
    let metadata = std::fs::metadata(&real).map_err(|_| gone())?;
    if !metadata.is_file() {
        return Err(FilesError::new(
            FilesErrorCode::InvalidPath,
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
            return Err(FilesError::new(
                FilesErrorCode::InvalidPath,
                "path is already shared as a folder",
            )
            .into())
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

#[cfg(test)]
#[path = "grant_tests.rs"]
mod tests;
