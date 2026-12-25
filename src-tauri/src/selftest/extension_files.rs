//! The test files of a run for the suites of extensions (spec 111 T048, research A5).
//!
//! An extension streams a file of the device it may read, and haex-vault's own places are never
//! reachable for it. So the run writes its files into a folder of the system's temporary directory,
//! names their paths in the call, and removes the folder when it ends.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use super::window_checks::FIXTURES;

/// The size of the data file: 1 MiB, enough for ranges at both ends.
pub const DATA_SIZE: usize = 1024 * 1024;

/// The folder of the run `run_id` under `temp`.
pub fn folder(temp: &Path, run_id: &str) -> PathBuf {
    temp.join(format!("haex-selftest-{run_id}"))
}

/// Writes the files into `dir` and names them: `data`, whose byte `i` is `i % 251`, so a range
/// read in the wrong place shows, and `film`, the video of the window checks.
pub fn write(dir: &Path) -> io::Result<BTreeMap<String, String>> {
    std::fs::create_dir_all(dir)?;
    let data: Vec<u8> = (0..DATA_SIZE).map(|i| (i % 251) as u8).collect();
    let film = FIXTURES
        .iter()
        .find(|(name, _, _)| *name == "video")
        .map(|(_, bytes, _)| *bytes)
        .unwrap_or_default();
    let mut files = BTreeMap::new();
    for (name, file, bytes) in [
        ("data", "data.bin", data.as_slice()),
        ("film", "film.mp4", film),
    ] {
        let path = dir.join(file);
        std::fs::write(&path, bytes)?;
        let path = std::path::absolute(&path)?;
        // A name that is not UTF-8 cannot be passed on as it is, and a changed one names no file.
        let path = path.into_os_string().into_string().map_err(|path| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("the path is not valid UTF-8: {}", path.to_string_lossy()),
            )
        })?;
        files.insert(name.to_owned(), path);
    }
    Ok(files)
}

/// Removes the folder of a run; one that is not there is no error.
pub fn remove(dir: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
