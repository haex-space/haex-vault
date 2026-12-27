//! Deleting a vault from this device (spec 001 US6, FR-023b–e, T072).

use std::fs;
use std::path::Path;

use haex_crdt::DatabaseLock;

use super::{delete_vault, remove_paused_vault};
use crate::error::HaexError;
use crate::instances::paths::get_pending_marker_path;
use crate::instances::paused::get_paused_marker_path;
use crate::instances::startup::cleanup_orphans_in_dir;
use crate::instances::vault_paths::VaultPaths;

/// A vault folder with every kind of file a vault keeps on the device.
fn vault(paths: &VaultPaths, name: &str) {
    let folder = paths.folder(name);
    for sub in ["agent-browser", "chat-files", "cli-tools", "home", "logs"] {
        fs::create_dir_all(folder.join(sub)).unwrap();
        fs::write(folder.join(sub).join("data"), name).unwrap();
    }
    for file in [
        "vault.db",
        "vault.db-wal",
        "vault.db-shm",
        "vault.db.lock",
        "vault.db.vault-id",
    ] {
        fs::write(folder.join(file), name).unwrap();
    }
}

/// Every file below `dir` with its content, sorted, to tell a folder untouched.
fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for entry in walk(dir) {
        let content = if entry.is_file() {
            fs::read(&entry).unwrap()
        } else {
            Vec::new()
        };
        out.push((entry.display().to_string(), content));
    }
    out.sort();
    out
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(walk(&path));
        }
        out.push(path);
    }
    out
}

fn setup() -> (tempfile::TempDir, VaultPaths) {
    let dir = tempfile::tempdir().unwrap();
    let paths = VaultPaths::new(dir.path());
    vault(&paths, "anna");
    vault(&paths, "ben");
    (dir, paths)
}

#[test]
fn the_whole_folder_of_the_vault_goes_and_the_other_vault_stays() {
    let (_dir, paths) = setup();
    let ben = snapshot(&paths.folder("ben"));

    delete_vault(&paths, "anna", None).unwrap();

    assert!(!paths.folder("anna").exists());
    assert_eq!(snapshot(&paths.folder("ben")), ben);
}

#[test]
fn the_vault_open_in_this_process_is_refused() {
    let (_dir, paths) = setup();
    let anna = snapshot(&paths.folder("anna"));

    let error = delete_vault(&paths, "anna", Some("anna")).unwrap_err();

    assert!(matches!(error, HaexError::InstanceActive { name } if name == "anna"));
    assert_eq!(snapshot(&paths.folder("anna")), anna);
}

#[test]
fn another_open_vault_does_not_stop_the_deletion() {
    let (_dir, paths) = setup();
    delete_vault(&paths, "anna", Some("ben")).unwrap();
    assert!(!paths.folder("anna").exists());
}

#[test]
fn a_vault_another_process_holds_is_refused() {
    let (_dir, paths) = setup();
    // What `Database::open` in another process holds while the vault is open there.
    let _open = DatabaseLock::try_acquire(&paths.database("anna")).unwrap();
    let anna = snapshot(&paths.folder("anna"));

    let error = delete_vault(&paths, "anna", None).unwrap_err();

    assert!(matches!(error, HaexError::VaultAlreadyOpenElsewhere));
    assert_eq!(snapshot(&paths.folder("anna")), anna);
}

#[test]
fn a_path_or_no_vault_name_is_refused() {
    let (dir, paths) = setup();
    let before = snapshot(dir.path());

    for name in ["../ben", "", ".moving-anna", "anna/..", "/tmp"] {
        let error = delete_vault(&paths, name, None).unwrap_err();
        assert!(
            matches!(error, HaexError::InvalidName { .. }),
            "{name:?} gave {error:?}"
        );
    }
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn a_vault_that_is_not_listed_is_not_found() {
    let (_dir, paths) = setup();

    let error = delete_vault(&paths, "carla", None).unwrap_err();
    assert!(matches!(error, HaexError::NotFound { name } if name == "carla"));

    // A creation still under way and a link that is paused are no vaults yet; their own cleanup
    // owns them.
    fs::write(get_pending_marker_path(&paths.database("anna")), b"").unwrap();
    fs::write(get_paused_marker_path(&paths.database("ben")), b"").unwrap();
    let anna = snapshot(&paths.folder("anna"));
    let ben = snapshot(&paths.folder("ben"));
    for name in ["anna", "ben"] {
        let error = delete_vault(&paths, name, None).unwrap_err();
        assert!(
            matches!(error, HaexError::NotFound { .. }),
            "{name}: {error:?}"
        );
    }
    assert_eq!(snapshot(&paths.folder("anna")), anna);
    assert_eq!(snapshot(&paths.folder("ben")), ben);
}

#[test]
fn a_leftover_the_os_refuses_waits_for_the_startup_cleanup() {
    let (_dir, paths) = setup();
    let folder = paths.folder("anna");
    // A folder where a file of the vault should be: removing it as a file fails.
    fs::remove_file(folder.join("vault.db-wal")).unwrap();
    fs::create_dir(folder.join("vault.db-wal")).unwrap();
    fs::write(folder.join("vault.db-wal").join("x"), b"x").unwrap();

    delete_vault(&paths, "anna", None).unwrap();

    // The vault is gone for every reader: no database, and the marker hides the rest.
    let database = paths.database("anna");
    assert!(!database.exists());
    assert!(get_pending_marker_path(&database).exists());

    fs::remove_dir_all(folder.join("vault.db-wal")).unwrap();
    cleanup_orphans_in_dir(&paths.vaults_dir()).unwrap();
    assert!(!folder.exists());
    assert!(paths.folder("ben").exists());
}

#[test]
fn a_paused_vault_goes_unless_another_process_holds_it() {
    let (_dir, paths) = setup();
    let database = paths.database("anna");
    fs::write(get_paused_marker_path(&database), b"").unwrap();
    let folder = paths.folder("anna");

    let held = DatabaseLock::try_acquire(&database).unwrap();
    let before = snapshot(&folder);
    assert!(matches!(
        remove_paused_vault(&database, "anna"),
        Err(HaexError::VaultAlreadyOpenElsewhere)
    ));
    assert_eq!(snapshot(&folder), before);
    drop(held);

    remove_paused_vault(&database, "anna").unwrap();
    assert!(!folder.exists());
}

#[test]
fn a_vault_without_a_paused_link_is_not_removed_as_one() {
    let (_dir, paths) = setup();
    let ben = snapshot(&paths.folder("ben"));

    assert!(matches!(
        remove_paused_vault(&paths.database("ben"), "ben"),
        Err(HaexError::NotFound { .. })
    ));
    assert_eq!(snapshot(&paths.folder("ben")), ben);
}

#[test]
fn a_paused_vault_whose_database_is_already_gone_can_still_be_removed() {
    let (_dir, paths) = setup();
    let database = paths.database("anna");
    fs::write(get_paused_marker_path(&database), b"").unwrap();
    fs::remove_file(&database).unwrap();

    remove_paused_vault(&database, "anna").unwrap();
    assert!(!paths.folder("anna").exists());
}

#[test]
fn a_paused_vault_whose_database_cannot_go_is_left_to_the_next_start() {
    let (_dir, paths) = setup();
    let database = paths.database("anna");
    fs::write(get_paused_marker_path(&database), b"").unwrap();
    // A folder in the place of the database is no file to remove.
    fs::remove_file(&database).unwrap();
    fs::create_dir(&database).unwrap();

    assert!(remove_paused_vault(&database, "anna").is_err());
    assert!(get_pending_marker_path(&database).exists());
    assert!(!get_paused_marker_path(&database).exists());
}
