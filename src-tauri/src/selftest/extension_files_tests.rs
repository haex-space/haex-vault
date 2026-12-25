//! The test files a run writes for an extension (spec 111 T048, research A5): a data file whose every
//! byte tells where it is, and the film of the window checks, in a folder of the temporary directory
//! that the run removes again.

use std::path::Path;

use super::extension_files::{folder, remove, write, DATA_SIZE};
use super::window_checks::FIXTURES;

#[test]
fn the_folder_of_a_run_is_named_after_the_run() {
    assert_eq!(
        folder(Path::new("/tmp"), "run-1"),
        Path::new("/tmp/haex-selftest-run-1")
    );
}

#[test]
fn the_data_file_and_the_film_are_written_and_their_paths_named() {
    let temp = tempfile::tempdir().expect("temp");
    let dir = folder(temp.path(), "run-1");

    let files = write(&dir).expect("written");

    let data = std::fs::read(&files["data"]).expect("data");
    assert_eq!(data.len(), DATA_SIZE);
    assert!(data
        .iter()
        .enumerate()
        .all(|(i, b)| usize::from(*b) == i % 251));
    let film = std::fs::read(&files["film"]).expect("film");
    assert_eq!(film, FIXTURES[0].1);
    assert!(Path::new(&files["data"]).is_absolute());
    assert_eq!(files.len(), 2);
}

#[test]
fn removing_takes_the_folder_and_a_missing_one_is_no_error() {
    let temp = tempfile::tempdir().expect("temp");
    let dir = folder(temp.path(), "run-1");
    write(&dir).expect("written");

    remove(&dir).expect("removed");
    assert!(!dir.exists());
    remove(&dir).expect("nothing to remove");
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_an_error_and_not_a_changed_name() {
    use std::os::unix::ffi::OsStrExt;

    let temp = tempfile::tempdir().expect("temp");
    let dir = temp.path().join(std::ffi::OsStr::from_bytes(b"run-\xff"));

    assert!(write(&dir).is_err());
}
