use std::fs;

use tempfile::TempDir;

use super::*;
use crate::instances::paused::mark_paused;
use crate::instances::vault_paths::DATABASE_FILE;

fn device() -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
    let root = TempDir::new().unwrap();
    let mark = root.path().join(DONE_MARK);
    let vaults = root.path().join("vaults");
    (root, mark, vaults)
}

fn add_vault(vaults: &Path, name: &str) -> std::path::PathBuf {
    let folder = vaults.join(name);
    fs::create_dir_all(&folder).unwrap();
    let database = folder.join(DATABASE_FILE);
    fs::write(&database, b"x").unwrap();
    database
}

#[test]
fn a_fresh_device_is_due_and_stays_unmarked() {
    let (_root, mark, vaults) = device();
    assert!(due(&mark, &vaults).unwrap());
    assert!(!mark.exists());
}

#[test]
fn a_marked_device_is_not_due() {
    let (_root, mark, vaults) = device();
    mark_done(&mark);
    assert!(!due(&mark, &vaults).unwrap());
}

#[test]
fn a_device_with_a_vault_gets_the_mark() {
    let (_root, mark, vaults) = device();
    add_vault(&vaults, "mine");
    assert!(!due(&mark, &vaults).unwrap());
    assert!(mark.exists());
}

#[test]
fn a_paused_link_counts_like_a_vault() {
    let (_root, mark, vaults) = device();
    let database = add_vault(&vaults, "linked");
    let now = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    mark_paused(&database, i64::try_from(now).unwrap()).unwrap();
    assert!(!due(&mark, &vaults).unwrap());
    assert!(mark.exists());
}

#[test]
fn a_mark_that_cannot_be_written_changes_no_answer() {
    let (root, _mark, vaults) = device();
    let mark = root.path().join("no-such-folder").join(DONE_MARK);
    add_vault(&vaults, "mine");
    assert!(!due(&mark, &vaults).unwrap());
    assert!(!mark.exists());
}
