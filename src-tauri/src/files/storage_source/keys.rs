//! Maps window paths to object keys and prefixes of a storage and back, and builds the file and folder entries the window shows.

use crate::files::kind::mime_for;
use crate::files::local::edit::{check_name, is_path_part, PortableName};
use crate::files::{Entry, EntryKind, FilesError, FilesErrorCode};

/// Whether `name` may name an ordinary entry of a storage: the rules of [`check_name`], and not the
/// form of an encrypted folder (spec 048), so it never shows as a damaged one.
pub fn check_storage_name(name: &str) -> Result<PortableName<'_>, FilesError> {
    let checked = check_name(name)?;
    if crate::files::encrypted::format::is_folder_prefix(name) {
        return Err(FilesError::new(
            FilesErrorCode::InvalidName,
            "this name is kept for encrypted folders",
        ));
    }
    Ok(checked)
}

/// The parts of a window path; `/` has none. `.`, `..` and empty parts are refused.
pub(crate) fn parts(path: &str) -> Result<Vec<&str>, FilesError> {
    let rest = path
        .strip_prefix('/')
        .ok_or_else(|| FilesError::invalid_path("a storage path starts with /"))?;
    if rest.is_empty() {
        return Ok(Vec::new());
    }
    let parts: Vec<&str> = rest.split('/').collect();
    if !parts.iter().all(|part| is_path_part(part)) {
        return Err(FilesError::invalid_path(
            "the path holds an empty part, . or ..",
        ));
    }
    Ok(parts)
}

/// The prefix of the folder `path` (`""` for `/`).
pub fn folder_prefix(path: &str) -> Result<String, FilesError> {
    Ok(parts(path)?.iter().map(|part| format!("{part}/")).collect())
}

/// The key of the file `path`.
pub fn object_key(path: &str) -> Result<String, FilesError> {
    let parts = parts(path)?;
    if parts.is_empty() {
        return Err(FilesError::invalid_path("the root is no file"));
    }
    Ok(parts.join("/"))
}

/// The window path of a key or a prefix.
pub fn path_of(key: &str) -> String {
    format!("/{}", key.trim_end_matches('/'))
}

pub(super) fn name_of(key: &str) -> String {
    key.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_owned()
}

pub(super) fn file_entry(key: &str, size: u64, modified_ms: Option<i64>) -> Entry {
    let name = name_of(key);
    Entry {
        mime: mime_for(&name).map(str::to_owned),
        hidden: name.starts_with('.'),
        path: path_of(key),
        name,
        kind: EntryKind::File,
        size: Some(size),
        modified_ms,
        symlink: false,
        no_access: false,
        haex_owned: false,
        encrypted: None,
        conflict: false,
    }
}

pub(super) fn folder_entry(prefix: &str) -> Entry {
    let name = if prefix.is_empty() {
        "/".to_owned()
    } else {
        name_of(prefix)
    };
    Entry {
        hidden: name.starts_with('.'),
        path: path_of(prefix),
        name,
        kind: EntryKind::Dir,
        size: None,
        modified_ms: None,
        mime: None,
        symlink: false,
        no_access: false,
        haex_owned: false,
        encrypted: None,
        conflict: false,
    }
}
