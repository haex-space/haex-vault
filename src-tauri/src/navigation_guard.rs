//! Where haex-vault's window may navigate (#1336, SEC-2). Text of a model or an agent can reach
//! the window as a link or a form; a remote page that took the window over could imitate the app
//! (it gets no IPC, but a user would type into it). Only the app, its extension frames and the
//! dev server are navigation targets; everything else is dropped. Links open in the system
//! through the opener plugin.

use url::Url;

/// Whether the window, or a frame of it, may load `target`. `probing` is a platform-probe run,
/// whose page is framed from the loopback.
pub fn allowed(target: &Url, probing: bool) -> bool {
    if !target.username().is_empty() || target.password().is_some() {
        return false;
    }
    let host = target.host_str();
    match (target.scheme(), host) {
        // WebKit and WebView2 / Android serve the app and the extension files under these.
        ("tauri", Some("localhost")) | ("haex-ext", Some("localhost")) => true,
        ("http" | "https", Some("tauri.localhost")) | ("http", Some("haex-ext.localhost")) => true,
        // A frame without a source of its own.
        ("about", _) => matches!(target.path(), "blank" | "srcdoc"),
        // The dev server is `build.devUrl` of tauri.conf.json.
        ("http", Some("localhost")) => cfg!(debug_assertions) && target.port() == Some(3030),
        ("http", Some("127.0.0.1")) => probing,
        _ => false,
    }
}

#[cfg(test)]
#[path = "navigation_guard_tests.rs"]
mod tests;
