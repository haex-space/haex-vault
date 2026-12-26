//! The names of the files an extension saves: cleaned for every system, and free in the folder.

use std::path::Path;

use crate::files::local::edit::portable_name;

/// The most files one `save_files` call writes.
pub(super) const MAX_SAVE_FILES: usize = 200;

/// The most bytes all files of one `save_files` call hold together (the limit of the extension
/// bounds each file alone).
pub(super) const MAX_SAVE_TOTAL_BYTES: usize = 512 * 1024 * 1024;

/// The longest name `safe_name` returns, in bytes; room is left for the ` (n)` of `free_name`
/// below the 255 bytes most file systems allow.
pub(super) const MAX_NAME_BYTES: usize = 200;

/// `total` plus `added` bytes, or `None` when that is more than one `save_files` call may write.
pub(super) fn within_budget(total: usize, added: usize) -> Option<usize> {
    total
        .checked_add(added)
        .filter(|sum| *sum <= MAX_SAVE_TOTAL_BYTES)
}

/// A character that a name must not hold: a control character, one that Windows refuses in a name
/// (`:` also opens an alternate data stream there), or one that reorders the text around it.
pub(super) fn forbidden_in_name(c: char) -> bool {
    c.is_control()
        || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*' | '\\')
        || matches!(
            c,
            '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

/// `name` reduced to a plain file name that every system accepts
/// ([`portable_name`]): no folders, no character that reorders text, no leading dot (prefixed with
/// `_`, so an extension cannot create a hidden configuration file such as `.bashrc`), at most
/// `MAX_NAME_BYTES` bytes. `None` when nothing is left.
pub(super) fn safe_name(name: &str) -> Option<String> {
    let plain: String = Path::new(name)
        .file_name()?
        .to_string_lossy()
        .chars()
        .map(|c| if forbidden_in_name(c) { '_' } else { c })
        .collect();
    let clean = |name: &str| portable_name(name, "_", MAX_NAME_BYTES, usize::MAX);
    let cleaned = clean(&plain);
    if cleaned.starts_with('.') {
        return Some(clean(&format!("_{cleaned}")));
    }
    Some(cleaned).filter(|cleaned| !cleaned.is_empty())
}

/// `name`, or `name (2)`, `name (3)`, ... before the last ending, the first one `taken` does not
/// know.
pub(super) fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_owned();
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map_or(name.to_owned(), |s| s.to_string_lossy().into_owned());
    let ending = path.extension().map(|e| e.to_string_lossy().into_owned());
    let mut n: u32 = 2;
    loop {
        let candidate = match &ending {
            Some(ending) => format!("{stem} ({n}).{ending}"),
            None => format!("{stem} ({n})"),
        };
        if !taken(&candidate) {
            return candidate;
        }
        n += 1;
    }
}
