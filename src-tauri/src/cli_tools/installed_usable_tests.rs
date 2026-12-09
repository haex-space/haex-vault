//! When an installation is usable, which version is in use and which folders are not versions.

use super::*;

#[test]
fn a_complete_installation_is_usable_with_its_program_path() {
    let dir = TempDir::new().unwrap();
    let vendor = claude();
    let version_dir = install(dir.path(), &vendor, "2.1.311", 40);
    let found = scan(dir.path(), &vendor, HOST);
    assert_eq!(found.len(), 1);
    let Found::Usable(installation) = &found[0] else {
        panic!("{found:?}")
    };
    assert_eq!(installation.version, "2.1.311");
    assert_eq!(installation.executable, version_dir.join("claude"));
    assert!(!installation.confirmed);
    assert_eq!(installation.marker.executable_size, 40);
    assert!(matches!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::Usable(_)
    ));
}

#[test]
fn a_package_program_is_found_at_the_path_the_catalog_names() {
    let dir = TempDir::new().unwrap();
    let vendor = codex();
    let version_dir = install(dir.path(), &vendor, "0.169.0", 12);
    let Resolution::Usable(installation) = resolve(dir.path(), &vendor, HOST) else {
        panic!("codex not usable")
    };
    assert_eq!(
        installation.executable,
        version_dir.join("bin").join("codex")
    );
}

#[test]
fn a_confirmed_marker_file_is_reported() {
    let dir = TempDir::new().unwrap();
    let vendor = claude();
    let version_dir = install(dir.path(), &vendor, "2.1.311", 4);
    fs::write(version_dir.join(CONFIRMED_FILE), "").unwrap();
    let Resolution::Usable(installation) = resolve(dir.path(), &vendor, HOST) else {
        panic!("not usable")
    };
    assert!(installation.confirmed);
}

#[test]
fn nothing_installed_is_not_installed() {
    let dir = TempDir::new().unwrap();
    let vendor = claude();
    assert_eq!(resolve(dir.path(), &vendor, HOST), Resolution::NotInstalled);
    assert_eq!(
        resolve(&dir.path().join("absent"), &vendor, HOST),
        Resolution::NotInstalled
    );
}

#[test]
fn a_folder_without_a_marker_is_never_usable() {
    let dir = TempDir::new().unwrap();
    let vendor = claude();
    let version_dir = dir.path().join("2.1.311");
    fs::create_dir_all(&version_dir).unwrap();
    fs::write(version_dir.join("claude"), "program").unwrap();
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Incomplete)
    );
}

#[test]
fn the_highest_usable_version_is_in_use_and_a_broken_newer_one_is_skipped() {
    let dir = TempDir::new().unwrap();
    let vendor = claude();
    install(dir.path(), &vendor, "2.1.9", 4);
    install(dir.path(), &vendor, "2.1.10", 4);
    let broken = install(dir.path(), &vendor, "2.2.0", 4);
    fs::remove_file(broken.join("claude")).unwrap();

    let found = scan(dir.path(), &vendor, HOST);
    let order: Vec<_> = found.iter().map(Found::version).collect();
    // Numeric order: 2.1.10 is newer than 2.1.9.
    assert_eq!(order, ["2.2.0", "2.1.10", "2.1.9"]);
    assert_eq!(usable_versions(&found), ["2.1.10", "2.1.9"]);
    let Resolution::Usable(installation) = resolve(dir.path(), &vendor, HOST) else {
        panic!("none usable")
    };
    assert_eq!(installation.version, "2.1.10");
}
