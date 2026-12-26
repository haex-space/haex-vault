//! Only folders of this device are watched.

use super::*;

#[test]
fn a_storage_place_is_not_watched() {
    let place = SyncRulePlace {
        location: SourceRef::Storage {
            storage_id: "s3".to_owned(),
        },
        path: "/x".to_owned(),
    };
    assert!(watch_place(&place, Arc::new(|| {})).is_none());
}

#[test]
fn a_device_folder_is_watched() {
    let dir = tempfile::tempdir().unwrap();
    let place = SyncRulePlace {
        location: SourceRef::Device,
        path: dir.path().to_string_lossy().into_owned(),
    };
    assert!(watch_place(&place, Arc::new(|| {})).is_some());
}

// ---- one file (spec 074 research R7) ----

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Long enough for the debounce and a slow CI machine.
const WAIT: Duration = Duration::from_secs(10);

fn counted_watch(
    folder: &std::path::Path,
    name: &str,
) -> (Arc<AtomicUsize>, Box<dyn std::any::Any + Send>) {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    let watch = watch_file(
        &SourceRef::Device,
        &folder.to_string_lossy(),
        name,
        Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }),
    )
    .expect("a file of this device is watched");
    (count, Box::new(watch))
}

fn wait_for(count: &AtomicUsize, at_least: usize) -> bool {
    let started = Instant::now();
    while started.elapsed() < WAIT {
        if count.load(Ordering::SeqCst) >= at_least {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn a_file_of_a_storage_is_not_watched() {
    let storage = SourceRef::Storage {
        storage_id: "s3".to_owned(),
    };
    assert!(watch_file(&storage, "/x", "f.txt", Arc::new(|| {})).is_none());
}

#[test]
fn a_write_to_the_file_wakes_the_rule() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::write(root.join("Haushalt.ods"), "eins").unwrap();
    let (count, _watch) = counted_watch(&root, "Haushalt.ods");
    std::fs::write(root.join("Haushalt.ods"), "zwei").unwrap();
    assert!(wait_for(&count, 1), "the change of the file was not heard");
}

#[test]
fn replacing_the_file_by_renaming_a_new_one_over_it_wakes_the_rule() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::write(root.join("Haushalt.ods"), "eins").unwrap();
    let (count, _watch) = counted_watch(&root, "Haushalt.ods");
    std::fs::write(root.join("Haushalt.ods.tmp"), "neu").unwrap();
    std::fs::rename(root.join("Haushalt.ods.tmp"), root.join("Haushalt.ods")).unwrap();
    assert!(wait_for(&count, 1), "the replacement was not heard");
}

#[test]
fn a_write_to_a_sibling_does_not_wake_the_rule() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::write(root.join("Haushalt.ods"), "eins").unwrap();
    let (count, _watch) = counted_watch(&root, "Haushalt.ods");
    std::fs::write(root.join("anderes.txt"), "x").unwrap();
    std::fs::write(root.join("anderes.txt"), "xy").unwrap();
    // Past the debounce, a change of the file itself would have been heard by now.
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(count.load(Ordering::SeqCst), 0, "a sibling woke the rule");
}

// ---- the folders of a rule ----

#[test]
fn reading_a_watched_folder_does_not_wake_the_rule() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/a.txt"), "eins").unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    let place = SyncRulePlace {
        location: SourceRef::Device,
        path: root.to_string_lossy().into_owned(),
    };
    let _watch = watch_place(
        &place,
        Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }),
    )
    .expect("a folder of this device is watched");
    std::fs::read_dir(&root).unwrap().count();
    std::fs::read_dir(root.join("sub")).unwrap().count();
    std::fs::read(root.join("sub/a.txt")).unwrap();
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(count.load(Ordering::SeqCst), 0, "a read woke the rule");
}

#[test]
fn a_two_way_rule_with_a_missing_folder_counts_as_not_watched() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let place = |name: &str| SyncRulePlace {
        location: SourceRef::Device,
        path: root.join(name).to_string_lossy().into_owned(),
    };
    std::fs::create_dir(root.join("a")).unwrap();
    let rule = SyncRule {
        id: "r".to_owned(),
        name: "r".to_owned(),
        source: place("a"),
        target: place("b"),
        source_kind: crate::file_sync::model::SyncRuleSourceKind::Folder,
        direction: SyncRuleDirection::Both,
        delete_mode: crate::file_sync::model::SyncRuleDeleteMode::Keep,
        interval_secs: 60,
        enabled: true,
        allow_decrypted: false,
        created_at: String::new(),
        updated_at: String::new(),
        last_run_at: None,
        last_outcome: None,
        last_error: None,
    };
    assert!(watch_sides(&rule, Arc::new(|| {})).is_none());
    std::fs::create_dir(root.join("b")).unwrap();
    assert!(watch_sides(&rule, Arc::new(|| {})).is_some());
}
