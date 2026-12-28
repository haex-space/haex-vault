//! The folder half of a deletion and its recovery (spec 112 T027, SC-006): a folder goes aside, comes
//! back when the rows cannot be deleted, and a start that finds one aside finishes or undoes the job.

use std::fs;
use std::path::Path;

use super::clear_folders::{hidden_name, hide, recover, remove, restore};

fn folder_with_file(root: &Path, name: &str) -> std::path::PathBuf {
    let folder = root.join(name);
    fs::create_dir_all(folder.join("sub")).expect("folder");
    fs::write(folder.join("sub").join("file"), b"data").expect("file");
    folder
}

#[test]
fn a_folder_goes_aside_and_is_then_removed() {
    let dir = tempfile::tempdir().expect("dir");
    let folder = folder_with_file(dir.path(), "cache");

    let hidden = hide(std::slice::from_ref(&folder)).expect("hide");

    assert!(!folder.exists());
    assert!(hidden_name(&folder).join("sub").join("file").exists());
    assert!(remove(&hidden).is_empty());
    assert!(!hidden_name(&folder).exists());
}

#[test]
fn a_folder_that_does_not_exist_is_skipped() {
    let dir = tempfile::tempdir().expect("dir");
    let hidden = hide(&[dir.path().join("missing")]).expect("hide");
    assert!(hidden.is_empty());
}

#[test]
fn a_folder_goes_back_when_the_rows_could_not_be_deleted() {
    let dir = tempfile::tempdir().expect("dir");
    let folder = folder_with_file(dir.path(), "reports");
    let hidden = hide(std::slice::from_ref(&folder)).expect("hide");

    let stuck = restore(&hidden);

    assert!(stuck.is_empty());
    assert!(
        folder.join("sub").join("file").exists(),
        "the folder is whole again"
    );
    assert!(!hidden_name(&folder).exists());
}

#[test]
fn a_leftover_from_an_earlier_deletion_does_not_block_the_next() {
    let dir = tempfile::tempdir().expect("dir");
    let folder = folder_with_file(dir.path(), "cache");
    fs::create_dir_all(hidden_name(&folder)).expect("leftover");

    let hidden = hide(std::slice::from_ref(&folder)).expect("hide");

    assert_eq!(hidden.len(), 1);
    assert!(!folder.exists());
}

#[test]
fn a_staged_only_folder_is_reused_by_a_retry() {
    let dir = tempfile::tempdir().expect("dir");
    let folder = dir.path().join("cache");
    let staged = folder_with_file(dir.path(), "cache");
    fs::rename(&staged, hidden_name(&folder)).expect("stage from an earlier attempt");

    let hidden = hide(std::slice::from_ref(&folder)).expect("retry");

    assert_eq!(hidden.len(), 1);
    assert_eq!(hidden[0].original, folder);
    assert!(remove(&hidden).is_empty());
    assert!(!hidden_name(&folder).exists());
}

#[test]
fn start_removes_a_folder_that_was_aside_when_no_rows_remain() {
    let dir = tempfile::tempdir().expect("dir");
    let folder = folder_with_file(dir.path(), "reports");
    hide(std::slice::from_ref(&folder)).expect("hide");

    let outcome = recover(std::slice::from_ref(&folder), false);

    assert_eq!(outcome.removed.len(), 1);
    assert!(outcome.restored.is_empty() && outcome.failed.is_empty());
    assert!(!folder.exists());
    assert!(!hidden_name(&folder).exists());
}

#[test]
fn recovery_finishes_every_folder_of_a_kind_after_partial_staging() {
    let dir = tempfile::tempdir().expect("dir");
    let first = folder_with_file(dir.path(), "first");
    let second = folder_with_file(dir.path(), "second");
    hide(std::slice::from_ref(&first)).expect("the first folder was staged");

    let outcome = recover(&[first.clone(), second.clone()], false);

    assert!(outcome.failed.is_empty(), "{outcome:?}");
    assert!(!first.exists() && !hidden_name(&first).exists());
    assert!(
        !second.exists(),
        "the folder not staged before the crash is removed"
    );
}

#[test]
fn a_folder_made_again_after_a_partial_removal_stays() {
    let dir = tempfile::tempdir().expect("dir");
    let folder = folder_with_file(dir.path(), "models");
    hide(std::slice::from_ref(&folder)).expect("hide");
    folder_with_file(dir.path(), "models");

    let outcome = recover(std::slice::from_ref(&folder), false);

    assert_eq!(outcome.removed, vec![hidden_name(&folder)]);
    assert!(folder.join("sub").join("file").exists(), "downloaded again");
    assert!(!hidden_name(&folder).exists());
}

#[test]
fn start_restores_a_folder_that_was_aside_when_the_rows_remain() {
    let dir = tempfile::tempdir().expect("dir");
    let folder = folder_with_file(dir.path(), "reports");
    hide(std::slice::from_ref(&folder)).expect("hide");

    let outcome = recover(std::slice::from_ref(&folder), true);

    assert_eq!(outcome.restored, vec![folder.clone()]);
    assert!(folder.join("sub").join("file").exists());
    assert!(!hidden_name(&folder).exists());
}

#[test]
fn start_never_puts_an_old_folder_over_a_live_one() {
    let dir = tempfile::tempdir().expect("dir");
    let folder = folder_with_file(dir.path(), "reports");
    hide(std::slice::from_ref(&folder)).expect("hide");
    fs::create_dir_all(&folder).expect("a live folder appeared");

    let outcome = recover(std::slice::from_ref(&folder), true);

    assert!(outcome.restored.is_empty());
    assert_eq!(outcome.failed.len(), 1);
    assert!(
        hidden_name(&folder).exists(),
        "the old folder is kept aside"
    );
}

#[test]
fn nothing_aside_means_nothing_to_do() {
    let dir = tempfile::tempdir().expect("dir");
    let folder = folder_with_file(dir.path(), "cache");
    assert_eq!(recover(&[folder], true), Default::default());
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A directory that a normal user cannot write to; `None` when this user can anyway (root).
    fn lock(path: &Path) -> Option<impl Drop> {
        struct Unlock(std::path::PathBuf);
        impl Drop for Unlock {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
            }
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o555)).expect("lock");
        let guard = Unlock(path.to_path_buf());
        if fs::write(path.join("probe"), b"x").is_ok() {
            return None;
        }
        Some(guard)
    }

    #[test]
    fn a_folder_that_cannot_be_renamed_leaves_the_others_whole() {
        let dir = tempfile::tempdir().expect("dir");
        let first = folder_with_file(dir.path(), "one");
        let locked_parent = dir.path().join("locked");
        fs::create_dir_all(&locked_parent).expect("parent");
        let second = folder_with_file(&locked_parent, "two");
        let Some(_guard) = lock(&locked_parent) else {
            return;
        };

        let result = hide(&[first.clone(), second.clone()]);

        let left = result.expect_err("the second cannot be renamed");
        assert_eq!(left.what, "two");
        assert!(
            first.join("sub").join("file").exists(),
            "the first went back"
        );
        assert!(second.join("sub").join("file").exists());
        assert!(!hidden_name(&first).exists());
    }

    #[test]
    fn a_file_that_cannot_be_removed_is_reported_and_stays_aside() {
        let dir = tempfile::tempdir().expect("dir");
        let folder = folder_with_file(dir.path(), "cache");
        let hidden = hide(std::slice::from_ref(&folder)).expect("hide");
        let sub = hidden_name(&folder).join("sub");
        let Some(_guard) = lock(&sub) else {
            return;
        };

        let left = remove(&hidden);

        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(left[0].what, "cache.deleting");
        assert!(
            hidden_name(&folder).exists(),
            "what stays is finished at the next start"
        );
    }
}
