//! The ways in which a marker, platform, program or package file makes an installation incomplete.

use super::*;

#[test]
fn a_marker_that_does_not_match_its_folder_or_vendor_is_incomplete() {
    let vendor = claude();
    for (folder, marker_vendor, marker_version) in [
        ("2.1.311", "claude", "2.1.310"),
        ("2.1.311", "codex", "2.1.311"),
    ] {
        let dir = TempDir::new().unwrap();
        let version_dir = install(dir.path(), &vendor, folder, 4);
        InstallMarker::new(
            marker_vendor,
            marker_version,
            PlatformKey::LinuxX64,
            &"a".repeat(64),
            1,
            4,
            vec![InstalledFile {
                path: "claude".into(),
                size: 4,
            }],
        )
        .write(&version_dir)
        .unwrap();
        assert_eq!(
            resolve(dir.path(), &vendor, HOST),
            Resolution::NeedsReinstall(Misfit::Incomplete),
            "{marker_vendor} {marker_version}"
        );
    }
}

#[test]
fn an_unreadable_marker_or_another_schema_is_incomplete() {
    let dir = TempDir::new().unwrap();
    let vendor = claude();
    let version_dir = install(dir.path(), &vendor, "2.1.311", 4);
    fs::write(version_dir.join(MARKER_FILE), "{ not json").unwrap();
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Incomplete)
    );
    let mut marker = InstallMarker::new(
        "claude",
        "2.1.311",
        PlatformKey::LinuxX64,
        &"a".repeat(64),
        1,
        4,
        vec![InstalledFile {
            path: "claude".into(),
            size: 4,
        }],
    );
    marker.schema = 2;
    marker.write(&version_dir).unwrap();
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Incomplete)
    );
}

#[test]
fn an_installation_for_another_platform_needs_a_reinstall_and_is_not_usable() {
    let dir = TempDir::new().unwrap();
    let vendor = claude();
    install_for(dir.path(), &vendor, "2.1.311", PlatformKey::DarwinArm64, 8);
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Platform)
    );
    let found = scan(dir.path(), &vendor, HOST);
    assert!(usable_versions(&found).is_empty());
    // The same files are fine on the platform they were installed for.
    assert!(matches!(
        resolve(dir.path(), &vendor, Some(PlatformKey::DarwinArm64)),
        Resolution::Usable(_)
    ));
    // A device no vendor releases for fits nothing.
    assert_eq!(
        resolve(dir.path(), &vendor, None),
        Resolution::NeedsReinstall(Misfit::Platform)
    );
}

#[test]
fn a_missing_program_or_one_of_another_size_is_incomplete() {
    let dir = TempDir::new().unwrap();
    let vendor = claude();
    let version_dir = install(dir.path(), &vendor, "2.1.311", 100);

    fs::write(version_dir.join("claude"), vec![7u8; 99]).unwrap();
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Incomplete),
        "a program cut short"
    );
    fs::write(version_dir.join("claude"), vec![7u8; 101]).unwrap();
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Incomplete),
        "a program of another size"
    );
    fs::remove_file(version_dir.join("claude")).unwrap();
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Incomplete),
        "a missing program"
    );
    fs::create_dir(version_dir.join("claude")).unwrap();
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Incomplete),
        "a folder where the program should be"
    );
}

#[test]
fn every_package_file_recorded_by_the_marker_must_exist_with_its_size() {
    let dir = TempDir::new().unwrap();
    let vendor = codex();
    let version_dir = install(dir.path(), &vendor, "0.169.0", 12);
    let mut marker = InstallMarker::read(&version_dir).unwrap();
    marker.files.push(InstalledFile {
        path: "lib/runtime.so".into(),
        size: 8,
    });
    marker.write(&version_dir).unwrap();
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Incomplete),
        "a package with a missing library is incomplete"
    );

    fs::create_dir_all(version_dir.join("lib")).unwrap();
    fs::write(version_dir.join("lib/runtime.so"), b"short").unwrap();
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Incomplete),
        "a package file with a different size is incomplete"
    );
    fs::write(version_dir.join("lib/runtime.so"), b"12345678").unwrap();
    assert!(matches!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::Usable(_)
    ));
}

#[test]
fn an_install_marker_cannot_name_paths_outside_its_version_folder() {
    let dir = TempDir::new().unwrap();
    let vendor = claude();
    let version_dir = install(dir.path(), &vendor, "2.1.311", 4);
    let mut marker = InstallMarker::read(&version_dir).unwrap();
    marker.files[0].path = "../outside".into();
    marker.write(&version_dir).unwrap();
    assert_eq!(
        resolve(dir.path(), &vendor, HOST),
        Resolution::NeedsReinstall(Misfit::Incomplete)
    );
}
