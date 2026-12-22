//! A device folder as a place: links skipped, an unreadable folder fails the listing (FR-022), the
//! rule trash and a failed move into it, hashes and text written without a part file left.

use std::path::PathBuf;

use super::*;

fn folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let real = std::fs::canonicalize(dir.path()).unwrap();
    (dir, real)
}

#[tokio::test]
async fn a_tree_lists_files_and_folders_and_skips_links() {
    let (_dir, root) = folder();
    std::fs::create_dir_all(root.join("a/b")).unwrap();
    std::fs::write(root.join("a/b/c.txt"), "abc").unwrap();
    std::fs::write(root.join("top.txt"), "t").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("top.txt"), root.join("link.txt")).unwrap();
    let place = DevicePlace::with_rule_trash(&root);
    let listing = place.list_tree(&CancellationToken::new()).await.unwrap();
    assert_eq!(
        listing.files.keys().collect::<Vec<_>>(),
        ["a/b/c.txt", "top.txt"]
    );
    assert_eq!(listing.files["a/b/c.txt"].size, 3);
    assert!(listing.files["a/b/c.txt"].mtime_ms > 0);
    assert_eq!(listing.folders.iter().collect::<Vec<_>>(), ["a", "a/b"]);
    #[cfg(unix)]
    assert_eq!(listing.skipped, [("link.txt".to_owned(), SkipReason::Link)]);
}

#[tokio::test]
async fn a_missing_root_is_unreachable() {
    let (_dir, root) = folder();
    let place = DevicePlace::with_rule_trash(root.join("gone"));
    let error = place
        .list_tree(&CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(error.code, FilesErrorCode::Unreachable);
}

#[cfg(unix)]
#[tokio::test]
async fn an_unreadable_folder_fails_the_listing() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, root) = folder();
    std::fs::create_dir_all(root.join("closed")).unwrap();
    std::fs::write(root.join("closed/x.txt"), "x").unwrap();
    std::fs::set_permissions(root.join("closed"), std::fs::Permissions::from_mode(0o000)).unwrap();
    // Root ignores permissions; nothing to check then.
    if std::fs::read_dir(root.join("closed")).is_ok() {
        return;
    }
    let place = DevicePlace::with_rule_trash(&root);
    let result = place.list_tree(&CancellationToken::new()).await;
    std::fs::set_permissions(root.join("closed"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(result.unwrap_err().code, FilesErrorCode::NoAccess);
}

#[tokio::test]
async fn the_rule_trash_keeps_the_path_and_rename_makes_folders() {
    let (_dir, root) = folder();
    std::fs::create_dir_all(root.join("a")).unwrap();
    std::fs::write(root.join("a/x.txt"), "x").unwrap();
    let place = DevicePlace::with_rule_trash(&root);
    let trashed = place.trash("a/x.txt", "run1").await.unwrap();
    assert_eq!(
        trashed,
        Trashed::Rule(".haex-trash/run1/a/x.txt".to_owned())
    );
    assert!(root.join(".haex-trash/run1/a/x.txt").is_file());
    assert!(!root.join("a/x.txt").exists());
    place
        .rename(".haex-trash/run1/a/x.txt", "b/c/x.txt")
        .await
        .unwrap();
    assert!(root.join("b/c/x.txt").is_file());
}

#[tokio::test]
async fn a_rename_does_not_replace_a_file_at_the_new_name() {
    let (_dir, root) = folder();
    std::fs::write(root.join("a.txt"), "moved").unwrap();
    // A file that appeared after the plan, or one the plan does not know by this spelling.
    std::fs::write(root.join("b.txt"), "unseen").unwrap();
    let place = DevicePlace::with_rule_trash(&root);
    let error = place.rename("a.txt", "b.txt").await.unwrap_err();
    assert_eq!(error.code, FilesErrorCode::Exists);
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "moved"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("b.txt")).unwrap(),
        "unseen"
    );
}

#[tokio::test]
async fn a_failed_move_into_the_trash_leaves_the_original() {
    let (_dir, root) = folder();
    std::fs::write(root.join("x.txt"), "x").unwrap();
    // A file where the rule trash would be.
    std::fs::write(root.join(".haex-trash"), "im Weg").unwrap();
    let place = DevicePlace::with_rule_trash(&root);
    assert!(place.trash("x.txt", "run1").await.is_err());
    assert!(root.join("x.txt").is_file());
}

#[tokio::test]
async fn hash_is_sha256_of_the_content() {
    let (_dir, root) = folder();
    std::fs::write(root.join("abc.txt"), "abc").unwrap();
    let place = DevicePlace::with_rule_trash(&root);
    assert_eq!(
        place
            .hash("abc.txt", &CancellationToken::new())
            .await
            .unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[tokio::test]
async fn text_is_written_whole_and_read_back_with_a_limit() {
    let (_dir, root) = folder();
    let place = DevicePlace::with_rule_trash(&root);
    assert_eq!(place.read_text(".haex-ignore", 10).await.unwrap(), None);
    place.write_text(".haex-ignore", "*.tmp\n").await.unwrap();
    assert_eq!(
        place
            .read_text(".haex-ignore", 10)
            .await
            .unwrap()
            .as_deref(),
        Some("*.tmp\n")
    );
    assert_eq!(
        place.read_text(".haex-ignore", 3).await.unwrap_err().code,
        FilesErrorCode::TooLarge
    );
    let names: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [".haex-ignore"], "no part file left");
}

#[tokio::test]
async fn stat_and_delete() {
    let (_dir, root) = folder();
    std::fs::write(root.join("x.txt"), "xy").unwrap();
    let place = DevicePlace::with_rule_trash(&root);
    assert_eq!(place.stat("x.txt").await.unwrap().unwrap().size, 2);
    place.delete("x.txt").await.unwrap();
    assert_eq!(place.stat("x.txt").await.unwrap(), None);
}

#[tokio::test]
async fn operations_reject_paths_that_are_not_normal_relative_names() {
    let (_dir, root) = folder();
    let place = DevicePlace::with_rule_trash(&root);
    let error = place.stat("../outside").await.unwrap_err();
    assert_eq!(error.code, FilesErrorCode::InvalidPath);
}

#[cfg(unix)]
#[tokio::test]
async fn operations_reject_symbolic_links_inside_the_place() {
    let (_dir, root) = folder();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("link")).unwrap();
    let place = DevicePlace::with_rule_trash(&root);
    let error = place.stat("link/secret.txt").await.unwrap_err();
    assert_eq!(error.code, FilesErrorCode::InvalidPath);
}
