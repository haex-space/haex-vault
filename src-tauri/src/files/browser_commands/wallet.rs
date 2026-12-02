//! "Add to Wallet" from the file browser (spec 092 US9, FR-045, FR-046). The window asks for the
//! files it wants to hand to Wallet's import or capture dialog and gets back a path for each: a file
//! of this device is used where it lies (never copied, never removed), a file of a storage or of
//! another device is copied into the folder of shared files, where the window's release of the
//! file removes it like a copy of the share target (FR-035). Nothing is read or imported here.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, State};
use ts_rs::TS;

use super::view::copy_object;
use super::{device_path, place_of, Place};
use crate::files::access::Want;
use crate::files::encrypted::route::{route, Route};
use crate::files::state::FilesState;
use crate::files::storage_source::StorageFiles;
use crate::files::{EntryKind, FilesError, SourceRef};
use crate::shared_files::{SharedFiles, SharedKind, MAX_BYTES, MAX_WAITING};
use crate::state::AppState;

/// A file ready for its dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct WalletStaged {
    /// Where the dialog reads it.
    pub path: String,
    pub name: String,
    /// Decides the dialog: the import for a pass file, the capture for a PDF or a picture.
    pub kind: SharedKind,
    /// The path is a copy in the folder of shared files, which the window removes once it is read.
    pub copied: bool,
}

/// Why a file was not handed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum WalletRefusal {
    /// Neither a pass file, a PDF nor a picture the capture reads.
    Unsupported,
    /// In an encrypted folder: a decrypted copy would need the notice of spec 048 FR-028.
    Encrypted,
    /// A copy would be over the limit of the shared files.
    TooLarge,
    /// A folder, or something that is no file.
    NotAFile,
    /// The file or its source could not be reached.
    Unreachable,
}

/// A file that was left out, by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct WalletRefused {
    pub name: String,
    pub reason: WalletRefusal,
}

/// The answer: one file's refusal never stops the others.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct WalletStaging {
    pub staged: Vec<WalletStaged>,
    pub refused: Vec<WalletRefused>,
}

/// Hands `paths` of `source` to Wallet: a path for each file its dialog can read, and the files
/// that were left out with the reason.
#[tauri::command]
pub async fn files_stage_for_wallet(
    app: AppHandle,
    state: State<'_, AppState>,
    files: State<'_, FilesState>,
    shared: State<'_, SharedFiles>,
    source: SourceRef,
    paths: Vec<String>,
) -> Result<WalletStaging, FilesError> {
    if paths.is_empty() || paths.len() > MAX_WAITING {
        return Err(FilesError::invalid_path("no files, or too many"));
    }
    let mut staging = WalletStaging::default();
    for path in &paths {
        let name = name_of(path);
        let outcome = match wallet_kind(&name) {
            None => Err(WalletRefusal::Unsupported),
            Some(kind) => match place_of(&app, &state, &files, &source, path, Want::Read).await {
                Err(_) => Err(WalletRefusal::Unreachable),
                Ok(Place::Device) => match device_path(&files, &source, path, Want::Read) {
                    Err(_) => Err(WalletRefusal::Unreachable),
                    Ok(real) => stage_device(real, name.clone(), kind).await,
                },
                Ok(Place::Storage {
                    files: storage,
                    path,
                    ..
                }) => stage_storage(&storage, &path, shared.directory(), name.clone(), kind).await,
            },
        };
        match outcome {
            Ok(staged) => staging.staged.push(staged),
            Err(reason) => staging.refused.push(WalletRefused { name, reason }),
        }
    }
    Ok(staging)
}

/// The kind of file Wallet takes by its name; mirrors `walletKindOf` of `src/lib/files/walletOffer.ts`.
fn wallet_kind(name: &str) -> Option<SharedKind> {
    SharedKind::of("", name)
}

/// The last part of a path, whatever separator it uses.
fn name_of(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// A file of this device, used where it lies.
pub(super) async fn stage_device(
    real: PathBuf,
    name: String,
    kind: SharedKind,
) -> Result<WalletStaged, WalletRefusal> {
    let meta = tokio::fs::metadata(&real)
        .await
        .map_err(|_| WalletRefusal::Unreachable)?;
    if !meta.is_file() {
        return Err(WalletRefusal::NotAFile);
    }
    Ok(WalletStaged {
        path: real.to_string_lossy().into_owned(),
        name,
        kind,
        copied: false,
    })
}

/// A file of a storage (or of another device), copied directly into `dir` under a name of its own
/// so two copies of one file never meet; the ending is kept, it tells the dialog what the file is.
pub(super) async fn stage_storage(
    storage: &StorageFiles,
    path: &str,
    dir: &Path,
    name: String,
    kind: SharedKind,
) -> Result<WalletStaged, WalletRefusal> {
    let entry = storage
        .stat(path)
        .await
        .map_err(|_| WalletRefusal::Unreachable)?;
    if entry.kind != EntryKind::File {
        return Err(WalletRefusal::NotAFile);
    }
    match route(storage, path).await {
        Ok(Route::Plain) => {}
        Ok(Route::Encrypted(_)) => return Err(WalletRefusal::Encrypted),
        Err(_) => return Err(WalletRefusal::Unreachable),
    }
    let size = entry.size.unwrap_or(0);
    if size > MAX_BYTES {
        return Err(WalletRefusal::TooLarge);
    }
    let target = dir.join(format!("{}{}", uuid::Uuid::new_v4(), ending_of(&name)));
    if copy_object(storage, path, size, &target).await.is_err() {
        // Only the file: the folder holds the copies of other files, too.
        let _ = tokio::fs::remove_file(&target).await;
        return Err(WalletRefusal::Unreachable);
    }
    Ok(WalletStaged {
        path: target.to_string_lossy().into_owned(),
        name,
        kind,
        copied: true,
    })
}

/// `.ending` of a name in lower case and letters and digits only; empty for none.
fn ending_of(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => {
            let ending: String = ending
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .map(|c| c.to_ascii_lowercase())
                .collect();
            if ending.is_empty() {
                ending
            } else {
                format!(".{ending}")
            }
        }
        _ => String::new(),
    }
}

#[cfg(test)]
#[path = "wallet_tests.rs"]
mod tests;
