use std::path::Path;

use tempfile::TempDir;

/// Try the memory-backed root where it is writable; otherwise use the system temporary directory.
pub(super) fn scratch_dir_at(preferred: &Path) -> TempDir {
    TempDir::new_in(preferred)
        .or_else(|_| TempDir::new())
        .expect("a temporary directory")
}

pub(super) fn scratch_dir() -> TempDir {
    scratch_dir_at(Path::new("/dev/shm"))
}
