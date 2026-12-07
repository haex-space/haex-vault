//! The platform-specific app discovery and launch implementations are kept together for this first
//! extraction so the shared `OpenApp` contract and dispatch remain reviewable in one place. Before
//! adding another platform or changing app discovery independently, split the three `platform`
//! implementations into `open_with/linux.rs`, `macos.rs`, and `windows.rs`, and move platform tests
//! beside their implementation.
//!
//! "Öffnen mit": the apps of this device that can open a file, so the person picks one instead of
//! the system's default. The best matches for the file's type come first (`recommended`); every
//! other app that takes files follows. An app is named by an `id` only this module hands out and
//! resolves again, so the window never passes a command line.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct OpenApp {
    pub id: String,
    pub name: String,
    pub recommended: bool,
}

/// Splits a command line into its words: spaces separate, double quotes group, a backslash
/// escapes inside quotes.
#[cfg(any(target_os = "linux", target_os = "windows", test))]
fn split_command(line: &str, windows: bool) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted && !windows => {
                if let Some(next) = chars.next() {
                    word.push(next);
                    started = true;
                }
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// Replaces `%NAME%` with the value of the environment variable `lookup` knows; unknown names
/// and placeholders such as `%1` stay as they are.
#[cfg(any(target_os = "windows", test))]
fn expand_env(word: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = word;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => match lookup(&after[..end]).filter(|_| end > 0) {
                Some(value) => {
                    out.push_str(&value);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push('%');
                    rest = after;
                }
            },
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(target_os = "linux")]
#[path = "open_with/platform_linux.rs"]
mod platform;

#[cfg(target_os = "macos")]
#[path = "open_with/platform_macos.rs"]
mod platform;

#[cfg(target_os = "windows")]
#[path = "open_with/platform_windows.rs"]
mod platform;

#[cfg(desktop)]
pub fn apps_for(file_name: &str) -> Vec<OpenApp> {
    platform::apps(file_name)
}

/// The icon of an app as a `data:` URL; none when the app has no icon this module can read.
#[cfg(desktop)]
pub fn icon_of(id: &str) -> Option<String> {
    use base64::Engine;
    let (mime, bytes) = platform::icon(id)?;
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

#[cfg(desktop)]
#[allow(clippy::result_unit_err)]
pub fn open_with(file_name: &str, path: &std::path::Path, id: &str) -> Result<(), ()> {
    platform::open(file_name, path, id)
}

/// The last step of "Mit System-App öffnen", the same for the file browser (spec 044 FR-014), the
/// password manager (spec 058 FR-010) and the chat (spec 072 US3): hands the local copy at `path`
/// to the app `with_app` names (`files_open_apps`), or to the system's default app. Making the copy,
/// the notice about it and removing it are the caller's part. The error carries nothing: the
/// opener's text can quote the path (spec 048 FR-013).
#[cfg(desktop)]
#[allow(clippy::result_unit_err)]
pub fn open_copy(
    app: &tauri::AppHandle,
    path: &std::path::Path,
    with_app: Option<&str>,
) -> Result<(), ()> {
    use tauri_plugin_opener::OpenerExt;
    match with_app.filter(|id| !id.is_empty()) {
        Some(id) => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            open_with(&name, path, id)
        }
        None => app
            .opener()
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(|_| ()),
    }
}

#[cfg(test)]
#[path = "open_with_tests.rs"]
mod tests;
