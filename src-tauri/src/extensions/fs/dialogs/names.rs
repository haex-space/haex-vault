//! Reducing a file name to one every system accepts: forbidden characters, device names, length limits and free names in a folder.

use std::path::Path;

/// The most files one `save_files` call writes.
pub(super) const MAX_SAVE_FILES: usize = 200;

/// The most bytes all files of one `save_files` call hold together (the limit of the extension
/// bounds each file alone).
pub(super) const MAX_SAVE_TOTAL_BYTES: usize = 512 * 1024 * 1024;

/// The longest name `safe_name` returns, in bytes; room is left for the ` (n)` of `free_name`
/// below the 255 bytes most file systems allow.
pub(super) const MAX_NAME_BYTES: usize = 200;

/// The longest ending that stays when `safe_name` cuts a name; a longer one is no ending.
pub(super) const MAX_ENDING_BYTES: usize = 20;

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

/// Whether Windows takes `name` for a device (`CON`, `NUL.txt`, `COM1`, ...).
pub(super) fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
        })
}

/// `name` cut to `MAX_NAME_BYTES`: the stem is shortened (at a character), the ending stays.
pub(super) fn shortened(name: String) -> String {
    if name.len() <= MAX_NAME_BYTES {
        return name;
    }
    let path = Path::new(&name);
    let ending = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .filter(|e| e.len() <= MAX_ENDING_BYTES);
    let stem = match &ending {
        Some(ending) => &name[..name.len() - ending.len() - 1],
        None => &name[..],
    };
    let room = MAX_NAME_BYTES - ending.as_ref().map_or(0, |e| e.len() + 1);
    let cut = (0..=room)
        .rev()
        .find(|at| stem.is_char_boundary(*at))
        .unwrap_or(0);
    let stem = stem[..cut].trim_end_matches(['.', ' ']);
    let stem = if stem.is_empty() { "_" } else { stem };
    match ending {
        Some(ending) => format!("{stem}.{ending}"),
        None => stem.to_owned(),
    }
}

/// `name` reduced to a plain file name that every system accepts: no folders, no character a
/// system refuses or that reorders text, no trailing dot or space, no device name of Windows
/// (prefixed with `_`), no leading dot (prefixed with `_`, so an extension cannot create a hidden
/// configuration file such as `.bashrc`), at most `MAX_NAME_BYTES` bytes. `None` when nothing is
/// left.
pub(super) fn safe_name(name: &str) -> Option<String> {
    let plain = Path::new(name).file_name()?.to_string_lossy().into_owned();
    let cleaned: String = plain
        .chars()
        .map(|c| if forbidden_in_name(c) { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim_end_matches(['.', ' ']);
    if cleaned.is_empty() {
        return None;
    }
    let named = if cleaned.starts_with('.') || is_device_name(cleaned) {
        format!("_{cleaned}")
    } else {
        cleaned.to_owned()
    };
    Some(shortened(named))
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
