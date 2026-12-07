//! The staging and run sweeps and that cleanup never follows symlinked ancestors.

use super::*;

#[test]
fn staging_folders_the_lock_and_strays_are_not_versions() {
    let dir = TempDir::new().unwrap();
    let vendor = claude();
    install(dir.path(), &vendor, "2.1.311", 4);
    fs::create_dir(dir.path().join(".2.2.0.0123.staging")).unwrap();
    fs::write(dir.path().join(".install.lock"), "").unwrap();
    fs::create_dir(dir.path().join("notes")).unwrap();
    fs::write(dir.path().join("3.0.0"), "a file, not a folder").unwrap();
    let found = scan(dir.path(), &vendor, HOST);
    assert_eq!(
        found.iter().map(Found::version).collect::<Vec<_>>(),
        ["2.1.311"]
    );
}

#[test]
fn the_staging_sweep_removes_interrupted_attempts_of_every_vendor_and_nothing_else() {
    let vault = TempDir::new().unwrap();
    let tools = vault.path().join("cli-tools");
    let claude_dir = tools.join("claude");
    let codex_dir = tools.join("codex");
    install(&claude_dir, &claude(), "2.1.311", 4);
    install(&codex_dir, &codex(), "0.169.0", 4);
    for staging in [
        claude_dir.join(".2.1.312.aaaa.staging"),
        codex_dir.join(".0.170.0.bbbb.staging"),
    ] {
        fs::create_dir_all(staging.join("deep")).unwrap();
        fs::write(staging.join("deep").join("x.part"), "half").unwrap();
    }
    fs::write(claude_dir.join(".install.lock"), "").unwrap();

    assert_eq!(sweep_staging(vault.path(), &tools), 2);

    assert!(!claude_dir.join(".2.1.312.aaaa.staging").exists());
    assert!(!codex_dir.join(".0.170.0.bbbb.staging").exists());
    assert!(claude_dir.join("2.1.311").join(MARKER_FILE).is_file());
    assert!(codex_dir.join("0.169.0").join(MARKER_FILE).is_file());
    assert!(claude_dir.join(".install.lock").is_file());
    assert_eq!(sweep_staging(vault.path(), &tools), 0, "idempotent");
    assert_eq!(sweep_staging(vault.path(), &vault.path().join("absent")), 0);
}

#[test]
fn the_staging_sweep_restores_a_backup_when_its_version_folder_is_missing() {
    let vault = TempDir::new().unwrap();
    let tools = vault.path().join("cli-tools");
    let claude_dir = tools.join("claude");
    let backup = claude_dir.join(".2.1.311.0123456789abcdef.backup");
    fs::create_dir_all(&backup).unwrap();
    fs::write(backup.join("kept"), "previous installation").unwrap();

    assert_eq!(sweep_staging(vault.path(), &tools), 1);

    assert_eq!(
        fs::read(claude_dir.join("2.1.311/kept")).unwrap(),
        b"previous installation"
    );
    assert!(!backup.exists());
}

#[test]
fn the_run_sweep_empties_the_run_root_and_keeps_it() {
    let dir = TempDir::new().unwrap();
    let run_root = dir.path().join("run");
    fs::create_dir_all(run_root.join("0a1b2c3d").join("tmp")).unwrap();
    fs::write(run_root.join("0a1b2c3d").join("auth.json"), "{}").unwrap();
    fs::create_dir_all(run_root.join("ffffffff")).unwrap();
    fs::write(run_root.join("stray"), "x").unwrap();

    assert_eq!(sweep_runs(dir.path(), &run_root), 3);

    assert!(run_root.is_dir());
    assert_eq!(fs::read_dir(&run_root).unwrap().count(), 0);
    assert_eq!(sweep_runs(dir.path(), &run_root), 0);
    assert_eq!(sweep_runs(dir.path(), &dir.path().join("absent")), 0);
}

#[cfg(unix)]
#[test]
fn cleanup_does_not_follow_symlinked_run_or_staging_ancestors() {
    use std::os::unix::fs::symlink;

    let vault = TempDir::new().unwrap();
    let outside_runs = TempDir::new().unwrap();
    fs::write(outside_runs.path().join("keep.txt"), "other vault").unwrap();
    let home = vault.path().join("home");
    symlink(outside_runs.path(), &home).unwrap();
    assert_eq!(sweep_runs(vault.path(), &home.join("run")), 0);
    assert_eq!(
        fs::read(outside_runs.path().join("keep.txt")).unwrap(),
        b"other vault"
    );

    let outside_tools = TempDir::new().unwrap();
    let linked_vendor = outside_tools.path().join("claude");
    let staging = linked_vendor.join(".2.1.312.deadbeef.staging");
    fs::create_dir_all(&staging).unwrap();
    fs::write(staging.join("keep.txt"), "other vault").unwrap();
    let tools = vault.path().join("cli-tools");
    fs::create_dir(&tools).unwrap();
    symlink(&linked_vendor, tools.join("claude")).unwrap();
    assert_eq!(sweep_staging(vault.path(), &tools), 0);
    assert_eq!(fs::read(staging.join("keep.txt")).unwrap(), b"other vault");

    let other_vault = TempDir::new().unwrap();
    symlink(outside_tools.path(), other_vault.path().join("cli-tools")).unwrap();
    assert_eq!(
        sweep_staging(other_vault.path(), &other_vault.path().join("cli-tools")),
        0
    );
    assert_eq!(fs::read(staging.join("keep.txt")).unwrap(), b"other vault");
}
