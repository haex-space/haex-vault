//! A crash during a model update never loses the working old file.

use std::fs;
use std::path::{Path, PathBuf};

use super::{backup_path, remove_backups, settle};
use crate::models::hash::sha256_file;
use crate::models::import::cleanup_staging_in_dir;

/// A models folder whose slug holds a backup with `old`, and the model file's path.
fn interrupted(old: &[u8]) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = tempfile::tempdir().expect("dir");
    let slug = root.path().join("slug");
    fs::create_dir_all(&slug).expect("slug");
    let file = slug.join("model.gguf");
    let backup = backup_path(&file);
    fs::write(&backup, old).expect("backup");
    (root, file, backup)
}

fn hash_of(bytes: &[u8]) -> String {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("bytes");
    fs::write(&path, bytes).expect("bytes");
    sha256_file(&path).expect("hash")
}

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).expect("model file")
}

#[test]
fn startup_puts_the_old_file_back_when_the_new_one_was_not_published() {
    let (root, file, backup) = interrupted(b"old");

    cleanup_staging_in_dir(root.path()).expect("cleanup");

    assert_eq!(read(&file), b"old");
    assert!(!backup.exists());
}

#[test]
fn startup_keeps_both_when_the_row_may_not_be_committed() {
    let (root, file, backup) = interrupted(b"old");
    fs::write(&file, b"new").expect("published");

    cleanup_staging_in_dir(root.path()).expect("cleanup");

    assert_eq!(read(&file), b"new");
    assert_eq!(read(&backup), b"old");
}

#[test]
fn a_row_with_the_old_hash_gets_the_old_file_back() {
    let (root, file, _) = interrupted(b"old");
    fs::write(&file, b"new").expect("published");

    settle(root.path(), &file, &hash_of(b"old")).expect("settle");
    assert_eq!(read(&file), b"old");

    // The load after it matches, so the other file goes.
    settle(root.path(), &file, &hash_of(b"old")).expect("settle");
    assert_eq!(remove_backups(&file).expect("backups"), 0);
}

#[test]
fn a_row_with_the_new_hash_drops_the_backup() {
    let (root, file, backup) = interrupted(b"old");
    fs::write(&file, b"new").expect("published");

    settle(root.path(), &file, &hash_of(b"new")).expect("settle");

    assert_eq!(read(&file), b"new");
    assert!(!backup.exists());
}

#[test]
fn an_unknown_hash_changes_nothing() {
    let (root, file, backup) = interrupted(b"old");
    fs::write(&file, b"new").expect("published");

    settle(root.path(), &file, &hash_of(b"other")).expect("settle");

    assert_eq!(read(&file), b"new");
    assert_eq!(read(&backup), b"old");
}
