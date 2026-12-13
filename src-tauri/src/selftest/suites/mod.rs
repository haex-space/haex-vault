//! The suites that ship with the app (spec 111 R6). The runner walks them in the order of [`all`].

pub mod files;
pub mod media;
pub mod memory;
pub mod platform;
pub mod vectors;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::suite::Suite;

fn free_bytes_nearest_existing(path: &Path) -> Option<u64> {
    let mut existing = path;
    while !existing.exists() {
        existing = existing.parent()?;
    }
    crate::models::download_check::free_bytes(existing)
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod files_tests;
#[cfg(test)]
#[path = "media_tests.rs"]
mod media_tests;
#[cfg(test)]
#[path = "memory_tests.rs"]
mod memory_tests;
#[cfg(test)]
#[path = "platform_tests.rs"]
mod platform_tests;

/// The free space of the disk a folder lies on, `None` when it cannot be found out.
pub type FreeBytes = Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

/// How big the files of the big-file checks are: more than the 64 MiB the memory may grow by
/// (spec 109 SC-001), so a read that keeps the file in memory shows.
pub const BIG_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// What the suites need from the running app.
#[derive(Clone)]
pub struct Env {
    /// The all-files permission, `Some` only on Android.
    pub all_files_access: Option<platform::AllFilesAccess>,
    /// The folder of this run for the files its checks make; the caller removes it at the end.
    pub scratch: PathBuf,
    /// The size of a big file.
    pub big_file_bytes: u64,
    pub free_bytes: FreeBytes,
    /// The connection to the window for the checks only it can run; `None` leaves them out.
    pub window: Option<Arc<crate::selftest::window_checks::WindowLink>>,
}

impl Default for Env {
    fn default() -> Self {
        Self {
            all_files_access: None,
            scratch: std::env::temp_dir().join("haex-selftest"),
            big_file_bytes: BIG_FILE_BYTES,
            free_bytes: Arc::new(free_bytes_nearest_existing),
            window: None,
        }
    }
}

/// Every suite of the app, in the order they run.
pub fn all(env: &Env) -> Vec<Suite> {
    let mut suites = vec![
        platform::suite(env.all_files_access.clone()),
        vectors::suite(),
        files::suite(env),
        media::suite(),
        memory::suite(env),
    ];
    suites.extend(
        env.window
            .clone()
            .map(crate::selftest::window_checks::suite),
    );
    suites
}
