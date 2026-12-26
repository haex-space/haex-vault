//! Where a window path of a request leads on the serving device (spec 056 research R3): a root
//! folder and a key below it, which [`crate::remote_storage::local::LocalStore`] resolves without
//! letting `..` or a link leave the root (FR-006). An own device's paths start at the file system
//! root (on Windows the first part is the drive, `/C:/…`); a contact's paths start at the root of
//! its share, which may lie in a storage or an encrypted folder of it (T081).

use std::path::{Path, PathBuf};

use crate::files::local::edit::is_path_part;
use crate::files::peer::wire::FailCode;
use crate::files::share::store::FileShareRow;
use crate::files::share::FileShareItemKind;
use crate::files::SourceRef;

/// A request's target: the folder it may not leave, and the key below it (`""` is the folder).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    pub root: PathBuf,
    pub key: String,
    /// For a share of a single file: its name, the only entry below `root` the contact sees.
    pub only: Option<String>,
}

impl Located {
    /// The path the request is about (not resolved; links are resolved by the caller).
    pub fn path(&self) -> PathBuf {
        let mut path = self.root.clone();
        for part in self.key.split('/').filter(|part| !part.is_empty()) {
            path.push(part);
        }
        path
    }

    /// The key as the prefix of a folder listing: `""` or ending in `/`.
    pub fn folder_prefix(&self) -> String {
        if self.key.is_empty() {
            String::new()
        } else {
            format!("{}/", self.key)
        }
    }
}

/// The parts of the window path `path`: it starts with `/`; no part is `.`, `..`, holds a `\` or a
/// NUL. Empty parts (`//`, a trailing `/`) are skipped.
pub fn parts(path: &str) -> Result<Vec<&str>, FailCode> {
    let rest = path.strip_prefix('/').ok_or(FailCode::Refused)?;
    let parts: Vec<&str> = rest.split('/').filter(|part| !part.is_empty()).collect();
    // Stricter than one name: a `\` separates on Windows.
    let bad = |part: &&str| !is_path_part(part) || part.contains('\\');
    if parts.iter().any(bad) {
        return Err(FailCode::Refused);
    }
    Ok(parts)
}

/// The path of an own device for the window path `path`.
pub fn on_device(path: &str) -> Result<Located, FailCode> {
    let (root, rest) = device_root(&parts(path)?)?;
    check_names(&rest)?;
    Ok(Located {
        root,
        key: rest.join("/"),
        only: None,
    })
}

/// The path a contact's `path` names in `share`: below the shared folder, or the shared file.
pub fn in_share(share: &FileShareRow, path: &str) -> Result<Located, FailCode> {
    if share.source != SourceRef::Device {
        // A share of a storage is reached through `in_storage`.
        return Err(FailCode::Unsupported);
    }
    let shared = on_device(&share.path)?.path();
    let rest = parts(path)?;
    check_names(&rest)?;
    match share.item_kind {
        FileShareItemKind::Folder => Ok(Located {
            root: shared,
            key: rest.join("/"),
            only: None,
        }),
        FileShareItemKind::File => {
            let (Some(parent), Some(name)) = (shared.parent(), shared.file_name()) else {
                return Err(FailCode::NotFound);
            };
            let name = name.to_string_lossy().into_owned();
            let key = match rest.as_slice() {
                [] => String::new(),
                [only] if *only == name => name.clone(),
                _ => return Err(FailCode::NotFound),
            };
            Ok(Located {
                root: parent.to_path_buf(),
                key,
                only: Some(name),
            })
        }
    }
}

/// Whether what a share names is still at its stored path `shared`, which was resolved when it
/// was shared: a link left there would lead the share elsewhere (FR-022).
pub fn unmoved(shared: &Path) -> std::io::Result<bool> {
    Ok(window_of(&std::fs::canonicalize(shared)?) == window_of(shared))
}

/// What a contact's `path` names in a share of a storage (T081): the window path of the folder it
/// may not leave, the key below it, and for a share of a single file its name.
pub fn in_storage(share: &FileShareRow, path: &str) -> Result<StorageAt, FailCode> {
    let shared = parts(&share.path)?;
    let rest = parts(path)?;
    let folder = |parts: &[&str]| format!("/{}", parts.join("/"));
    match share.item_kind {
        FileShareItemKind::Folder => Ok(StorageAt {
            folder: folder(&shared),
            key: rest.join("/"),
            only: None,
        }),
        FileShareItemKind::File => {
            let Some((name, parent)) = shared.split_last() else {
                return Err(FailCode::NotFound);
            };
            let key = match rest.as_slice() {
                [] => String::new(),
                [only] if only == name => (*name).to_owned(),
                _ => return Err(FailCode::NotFound),
            };
            Ok(StorageAt {
                folder: folder(parent),
                key,
                only: Some((*name).to_owned()),
            })
        }
    }
}

/// A target in a storage: the window path of the folder it may not leave, the key below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageAt {
    pub folder: String,
    pub key: String,
    /// For a share of a single file: its name, the only entry below `folder` the contact sees.
    pub only: Option<String>,
}

impl StorageAt {
    /// The window path in the storage the request is about.
    pub fn path(&self) -> String {
        match (self.folder.trim_end_matches('/'), self.key.as_str()) {
            ("", "") => "/".to_owned(),
            (folder, "") => folder.to_owned(),
            (folder, key) => format!("{folder}/{key}"),
        }
    }
}

/// The root folder and the parts below it.
#[cfg(not(windows))]
fn device_root<'a>(parts: &[&'a str]) -> Result<(PathBuf, Vec<&'a str>), FailCode> {
    Ok((PathBuf::from("/"), parts.to_vec()))
}

/// The drive and the parts below it; the list of drives itself comes with the delivery for own
/// devices.
#[cfg(windows)]
fn device_root<'a>(parts: &[&'a str]) -> Result<(PathBuf, Vec<&'a str>), FailCode> {
    let Some((drive, rest)) = parts.split_first() else {
        return Err(FailCode::Unsupported);
    };
    let letter = drive
        .strip_suffix(':')
        .filter(|letter| letter.len() == 1 && letter.chars().all(|c| c.is_ascii_alphabetic()))
        .ok_or(FailCode::Refused)?;
    Ok((
        PathBuf::from(format!("{}:\\", letter.to_ascii_uppercase())),
        rest.to_vec(),
    ))
}

/// On Windows a name with `:` would name another stream of a file.
fn check_names(parts: &[&str]) -> Result<(), FailCode> {
    if cfg!(windows) && parts.iter().any(|part| part.contains(':')) {
        return Err(FailCode::Refused);
    }
    Ok(())
}

/// The window path of the device path `path`: the same on Unix, `/C:/…` on Windows.
pub fn window_of(path: &Path) -> String {
    if cfg!(windows) {
        windows_window(&path.to_string_lossy())
    } else {
        path.to_string_lossy().into_owned()
    }
}

/// [`window_of`] for a Windows path, also for one `canonicalize` returned (`\\?\C:\…`).
fn windows_window(path: &str) -> String {
    let plain = path.strip_prefix(r"\\?\").unwrap_or(path);
    format!("/{}", plain.replace('\\', "/").trim_end_matches('/'))
}

#[cfg(test)]
#[path = "roots_tests.rs"]
mod tests;
