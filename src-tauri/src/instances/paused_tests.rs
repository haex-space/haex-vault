use std::fs;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::instances::startup::cleanup_orphans_at;

const DAY: Duration = Duration::from_millis(MAX_AGE_MS as u64);

/// A vault folder `name` in `dir` with its database, marked pending as a link makes it.
fn link_vault(dir: &Path, name: &str) -> PathBuf {
    let folder = dir.join(name);
    fs::create_dir_all(&folder).unwrap();
    let database = folder.join(DATABASE_FILE);
    fs::write(&database, b"partly filled").unwrap();
    fs::write(get_pending_marker_path(&database), b"").unwrap();
    database
}

fn at(ms: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(ms)
}

#[test]
fn pausing_swaps_the_pending_marker_for_the_paused_one() {
    let dir = tempfile::tempdir().unwrap();
    let database = link_vault(dir.path(), "anna");

    mark_paused(&database, 5_000).unwrap();

    assert!(is_paused(&database));
    assert!(!get_pending_marker_path(&database).exists());
}

#[test]
fn the_paused_marker_carries_the_start_of_the_transfer_and_no_content() {
    let dir = tempfile::tempdir().unwrap();
    let database = link_vault(dir.path(), "anna");

    mark_paused(&database, 5_000).unwrap();

    assert_eq!(
        fs::read(get_paused_marker_path(&database)).unwrap(),
        b"",
        "no key and no secret in a marker"
    );
    assert_eq!(expires_at(&database), Some(5_000 + MAX_AGE_MS as u64));
}

#[test]
fn a_second_pause_keeps_one_marker_and_the_last_start() {
    let dir = tempfile::tempdir().unwrap();
    let database = link_vault(dir.path(), "anna");

    mark_paused(&database, 1_000).unwrap();
    mark_paused(&database, 2_000).unwrap();

    assert_eq!(expires_at(&database), Some(2_000 + MAX_AGE_MS as u64));
}

#[test]
fn a_vault_without_the_marker_has_no_end_and_is_not_paused() {
    let dir = tempfile::tempdir().unwrap();
    let database = link_vault(dir.path(), "anna");

    assert!(!is_paused(&database));
    assert_eq!(expires_at(&database), None);
}

#[test]
fn the_end_counts_from_the_start_of_the_transfer_not_from_the_pause() {
    let dir = tempfile::tempdir().unwrap();
    let database = link_vault(dir.path(), "anna");
    // Started at hour 0, paused at hour 23: the vault goes at hour 24, not at hour 47.
    mark_paused(&database, 0).unwrap();

    assert!(!is_expired(
        &database,
        at(0) + DAY - Duration::from_millis(1)
    ));
    assert!(is_expired(&database, at(0) + DAY));
    assert!(is_expired(&database, at(0) + DAY + Duration::from_secs(1)));
}

#[test]
fn a_vault_paused_at_once_stays_for_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let database = link_vault(dir.path(), "anna");
    mark_paused(&database, 7_000).unwrap();

    assert!(!is_expired(&database, at(7_000)));
    assert!(!is_expired(
        &database,
        at(7_000) + DAY - Duration::from_millis(1)
    ));
    assert!(is_expired(&database, at(7_000) + DAY));
}

#[test]
fn the_startup_keeps_a_paused_vault_inside_the_retention_and_takes_back_one_past_it() {
    let dir = tempfile::tempdir().unwrap();
    let young = link_vault(dir.path(), "young");
    let old = link_vault(dir.path(), "old");
    mark_paused(&young, 1_000_000).unwrap();
    mark_paused(&old, 0).unwrap();

    let removed = cleanup_orphans_at(dir.path(), at(0) + DAY + Duration::from_secs(1)).unwrap();

    assert_eq!(removed, 1);
    assert!(young.exists() && is_paused(&young), "the young one stays");
    assert!(
        !dir.path().join("old").exists(),
        "the old one goes, folder and all"
    );
}

#[test]
fn the_startup_takes_a_pending_vault_back_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let pending = link_vault(dir.path(), "half");

    let removed = cleanup_orphans_at(dir.path(), at(0)).unwrap();

    assert_eq!(removed, 1);
    assert!(!pending.exists());
}

#[test]
fn a_crash_between_the_two_markers_leaves_a_vault_that_counts_as_paused() {
    let dir = tempfile::tempdir().unwrap();
    let database = link_vault(dir.path(), "anna");
    // The paused marker was written, the pending one not yet removed.
    mark_paused(&database, 1_000).unwrap();
    fs::write(get_pending_marker_path(&database), b"").unwrap();

    let removed = cleanup_orphans_at(dir.path(), at(2_000)).unwrap();

    assert_eq!(removed, 0, "kept");
    assert!(database.exists());
    assert!(
        !get_pending_marker_path(&database).exists(),
        "the leftover marker that would take it back is gone"
    );
}

#[test]
fn taking_a_paused_vault_back_removes_both_markers_and_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let database = link_vault(dir.path(), "anna");
    mark_paused(&database, 1_000).unwrap();

    assert!(crate::instances::cleanup::take_back(&database));

    assert!(!dir.path().join("anna").exists());
}

#[test]
fn only_paused_vaults_within_the_retention_are_listed_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let b = link_vault(dir.path(), "beta");
    let a = link_vault(dir.path(), "alpha");
    let gone = link_vault(dir.path(), "gone");
    let _plain = link_vault(dir.path(), "plain");
    mark_paused(&a, 10_000).unwrap();
    mark_paused(&b, 20_000).unwrap();
    mark_paused(&gone, 0).unwrap();
    fs::create_dir_all(dir.path().join(".moving-x")).unwrap();

    let listed = list_paused(dir.path(), at(30_000) + DAY / 2 + Duration::from_secs(1));

    // `gone` started at 0 and is past a day only after DAY; at DAY/2 + 30 s it is still young.
    assert_eq!(
        listed.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
        ["alpha", "beta", "gone"],
        "by name, the pending one left out"
    );
    let later = list_paused(dir.path(), at(0) + DAY + Duration::from_secs(1));
    assert_eq!(
        later.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
        ["alpha", "beta"],
        "the one past its day is not listed"
    );
    assert_eq!(later[0].expires_at, 10_000 + MAX_AGE_MS as u64);
}

#[test]
fn a_missing_folder_has_no_paused_vaults() {
    let dir = tempfile::tempdir().unwrap();

    assert!(list_paused(&dir.path().join("none"), at(0)).is_empty());
}

#[test]
fn clearing_removes_the_marker_and_asking_again_is_no_error() {
    let dir = tempfile::tempdir().unwrap();
    let database = link_vault(dir.path(), "anna");
    mark_paused(&database, 1_000).unwrap();

    clear(&database).unwrap();
    clear(&database).unwrap();

    assert!(!is_paused(&database));
}
