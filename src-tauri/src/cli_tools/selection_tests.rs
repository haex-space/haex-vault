//! The chosen version and what follows it (spec 122, T010).

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use super::{choose, read};
use crate::cli_tools::catalog::Catalog;
use crate::cli_tools::installed::{self, InstallMarker, InstalledFile, Resolution};
use crate::cli_tools::platform::PlatformKey;

const HOST: PlatformKey = PlatformKey::LinuxX64;

fn install(dir: &Path, version: &str) {
    let folder = dir.join(version);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("claude"), b"program").unwrap();
    let files = vec![InstalledFile {
        path: "claude".into(),
        size: 7,
    }];
    InstallMarker::new("claude", version, HOST, &"a".repeat(64), 1, 7, files)
        .write(&folder)
        .unwrap();
}

fn in_use(dir: &Path, host: PlatformKey) -> Option<String> {
    let claude = Catalog::shipped().vendor("claude").unwrap();
    match installed::resolve(dir, claude, Some(host)) {
        Resolution::Usable(installation) => Some(installation.version),
        _ => None,
    }
}

#[test]
fn the_chosen_version_is_used_and_the_highest_without_a_choice() {
    let dir = TempDir::new().unwrap();
    install(dir.path(), "2.1.355");
    install(dir.path(), "9.0.0");
    assert_eq!(in_use(dir.path(), HOST).as_deref(), Some("9.0.0"));

    choose(dir.path(), "9.0.0").unwrap();
    assert_eq!(read(dir.path()), None, "the highest needs no choice");

    choose(dir.path(), "2.1.355").unwrap();
    assert_eq!(read(dir.path()).as_deref(), Some("2.1.355"));
    assert_eq!(in_use(dir.path(), HOST).as_deref(), Some("2.1.355"));

    // A choice whose folder is gone is ignored.
    fs::remove_dir_all(dir.path().join("2.1.355")).unwrap();
    assert_eq!(in_use(dir.path(), HOST).as_deref(), Some("9.0.0"));
}

#[test]
fn once_the_chosen_version_is_proven_the_others_are_removed() {
    let dir = TempDir::new().unwrap();
    install(dir.path(), "2.1.355");
    install(dir.path(), "9.0.0");
    choose(dir.path(), "2.1.355").unwrap();
    installed::confirm(dir.path(), "2.1.355").unwrap();

    let claude = Catalog::shipped().vendor("claude").unwrap();
    let removed = installed::prune_older(dir.path(), claude, Some(HOST), &|_| false);
    assert_eq!(removed, 1);
    assert!(!dir.path().join("9.0.0").exists());
}

#[test]
fn a_version_that_is_not_listed_runs_on_a_cpu_without_avx2_like_the_listed_ones() {
    let dir = TempDir::new().unwrap();
    install(dir.path(), "9.0.0");
    assert_eq!(
        in_use(dir.path(), PlatformKey::LinuxX64Baseline).as_deref(),
        Some("9.0.0")
    );
}

#[test]
fn a_choice_that_cannot_be_removed_is_an_error() {
    let dir = TempDir::new().unwrap();
    install(dir.path(), "1.0.0");
    // A folder in the place of the file cannot be removed as one.
    fs::create_dir(dir.path().join("selected")).unwrap();

    assert!(choose(dir.path(), "1.0.0").is_err());
}
