//! The rows of interrupted copies (spec 125 US4): whose they are, how long they stay, and that only a
//! transfer's own part file is ever deleted.

use std::path::Path;

use uuid::Uuid;

use super::*;
use crate::remote_storage::test_support::vault;

const DAY: i64 = 24 * 60 * 60 * 1000;

fn item(name: &str, size: u64) -> Item {
    Item {
        from: format!("ordner/{name}"),
        rel: vec!["ordner".to_owned(), name.to_owned()],
        size,
        modified_ms: None,
        folder: false,
        encrypted: None,
    }
}

fn copy(id: &str, target: &Path) -> Interrupted {
    Interrupted {
        id: id.to_owned(),
        source_id: "share:1".to_owned(),
        target: target.to_string_lossy().into_owned(),
        items: vec![item("a", 10), item("b", 20)],
        state: State::default(),
    }
}

fn part_in(folder: &Path) -> PathBuf {
    folder.join(format!(".b.haex-part-{}", Uuid::new_v4()))
}

fn at(part: &Path) -> State {
    State {
        items_done: 1,
        current: Some(Current {
            place: part.with_file_name("b"),
            part: part.to_path_buf(),
            etag: Some("v1".to_owned()),
            checkpoint: 5,
            part_sha256: Some("cd".to_owned()),
            last_step: Some(LastStep {
                path: part.with_file_name("b (2)"),
                size: 20,
                sha256: "ab".to_owned(),
            }),
        }),
    }
}

fn written(db: &VaultDb, device: Uuid, copy: &Interrupted, now: i64) {
    db.write_blocking(|tx| {
        insert(tx, device, copy, now)?;
        save(tx, &copy.id, &copy.state, now)
    })
    .expect("write");
}

fn ids(db: &VaultDb, device: Uuid) -> Vec<String> {
    let copies = db
        .read_blocking(|q| list(q, device, i64::MAX))
        .expect("list");
    copies.into_iter().map(|copy| copy.id).collect()
}

#[test]
fn a_row_comes_back_as_it_was_written() {
    let (_dir, db) = vault();
    let (device, target) = (Uuid::new_v4(), tempfile::tempdir().unwrap());
    let mut copy = copy("1", target.path());
    copy.state = at(&part_in(target.path()));
    written(&db, device, &copy, 7);
    let found = db
        .read_blocking(|q| load(q, device, "1"))
        .expect("read")
        .expect("the row");
    assert_eq!(found.state, copy.state);
    assert_eq!(
        (found.source_id.as_str(), found.target),
        ("share:1", copy.target)
    );
    assert_eq!(found.items[1].rel, ["ordner", "b"]);
    assert_eq!(
        (found.items[1].from.as_str(), found.items[1].size),
        ("ordner/b", 20)
    );
}

#[test]
fn a_copy_tells_its_name_and_how_far_it_is() {
    let target = tempfile::tempdir().unwrap();
    let mut copy = copy("1", target.path());
    assert_eq!((copy.bytes_done(), copy.bytes_total()), (0, 30));
    copy.state = at(&part_in(target.path()));
    assert_eq!(copy.name(), "ordner");
    assert_eq!(
        copy.bytes_done(),
        15,
        "the finished file and the checkpoint"
    );
}

#[test]
fn another_device_sees_nothing_of_it() {
    let (_dir, db) = vault();
    let (device, target) = (Uuid::new_v4(), tempfile::tempdir().unwrap());
    let part = part_in(target.path());
    std::fs::write(&part, "teil").unwrap();
    let mut copy = copy("1", target.path());
    copy.state = at(&part);
    written(&db, device, &copy, 0);

    let other = Uuid::new_v4();
    assert!(ids(&db, other).is_empty());
    discard_expired(&db, &TransferManager::default(), other, 31 * DAY);
    assert_eq!(ids(&db, device), ["1"]);
    assert!(part.exists());
}

#[test]
fn after_thirty_days_the_partial_data_goes_with_its_row() {
    let (_dir, db) = vault();
    let (device, target) = (Uuid::new_v4(), tempfile::tempdir().unwrap());
    let (old, new) = (part_in(target.path()), part_in(target.path()));
    for (id, part, now) in [("old", &old, 0), ("new", &new, 2 * DAY)] {
        std::fs::write(part, "teil").unwrap();
        let mut copy = copy(id, target.path());
        copy.state = at(part);
        written(&db, device, &copy, now);
    }
    let transfers = TransferManager::default();
    let taken = transfers.reserve("old").expect("free");
    assert!(transfers.reserve("old").is_none(), "one action at a time");
    discard_expired(&db, &transfers, device, 31 * DAY);
    assert_eq!(ids(&db, device), ["old", "new"], "the window has it");
    drop(taken);
    discard_expired(&db, &transfers, device, 31 * DAY);
    assert_eq!(ids(&db, device), ["new"]);
    assert!(!old.exists() && new.exists());
}

#[test]
fn only_an_own_part_file_is_ever_deleted() {
    let target = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let id = Uuid::new_v4();
    let kept = [
        target.path().join("brief.txt"),
        target.path().join(".b.haex-part-1"),
        target.path().join(format!("b.haex-part-{id}")),
        elsewhere.path().join(format!(".b.haex-part-{id}")),
    ];
    for path in kept {
        std::fs::write(&path, "wichtig").unwrap();
        let mut copy = copy("1", target.path());
        copy.state = at(&path);
        copy.remove_part().expect("nothing to do");
        assert!(path.exists(), "{path:?} is not a part file of the copy");
    }
}

#[test]
fn a_part_file_that_is_gone_does_not_keep_the_row() {
    let (_dir, db) = vault();
    let (device, target) = (Uuid::new_v4(), tempfile::tempdir().unwrap());
    let mut copy = copy("1", target.path());
    copy.state = at(&part_in(target.path()));
    written(&db, device, &copy, 0);
    discard(&db, &copy).expect("discard");
    assert!(ids(&db, device).is_empty());
}

#[test]
fn a_target_that_is_not_there_keeps_the_row_until_the_user_discards_it() {
    let (_dir, db) = vault();
    let (device, drive) = (Uuid::new_v4(), tempfile::tempdir().unwrap());
    let (target, unplugged) = (drive.path().join("ziel"), drive.path().join("weg"));
    std::fs::create_dir(&target).unwrap();
    let part = part_in(&target);
    std::fs::write(&part, "teil").unwrap();
    let mut copy = copy("1", &target);
    copy.state = at(&part);
    written(&db, device, &copy, 0);
    let transfers = TransferManager::default();

    std::fs::rename(&target, &unplugged).unwrap();
    discard_expired(&db, &transfers, device, 31 * DAY);
    assert_eq!(ids(&db, device), ["1"], "its partial data is still there");

    // Closed between two files it has no part file, and is worth as much.
    let between = Interrupted {
        id: "2".to_owned(),
        state: State {
            items_done: 1,
            current: None,
        },
        ..copy.clone()
    };
    written(&db, device, &between, 0);
    discard_expired(&db, &transfers, device, 31 * DAY);
    assert_eq!(ids(&db, device), ["1", "2"]);

    std::fs::rename(&unplugged, &target).unwrap();
    discard_expired(&db, &transfers, device, 31 * DAY);
    assert!(ids(&db, device).is_empty() && !part.exists());

    written(&db, device, &copy, 0);
    std::fs::remove_dir(&target).unwrap();
    discard(&db, &copy).expect("the user gives it up");
    assert!(ids(&db, device).is_empty());
}

#[test]
fn a_copy_does_not_go_on_into_a_folder_that_is_not_there() {
    let folder = tempfile::tempdir().unwrap();
    let target = folder.path().join("stick");
    let copy = copy("1", &target);
    let refused = copy.may_go_on(&target, || Ok(()));
    assert_eq!(refused.unwrap_err().code, FilesErrorCode::NotFound);
    assert!(!target.exists(), "it is not made anew");
    std::fs::create_dir(&target).unwrap();
    copy.may_go_on(&target, || Ok(())).expect("it is back");
    let elsewhere = copy.may_go_on(folder.path(), || Ok(()));
    assert_eq!(elsewhere.unwrap_err().code, FilesErrorCode::NotFound);
}

fn fits(copy: &Interrupted, free: u64) -> bool {
    copy.fits(free, || Ok(())).expect("nothing ends it")
}

#[test]
fn only_what_is_there_needs_no_more_room() {
    let target = tempfile::tempdir().unwrap();
    let part = part_in(target.path());
    let mut copy = copy("1", target.path());
    copy.state = at(&part);
    let step = copy.state.current.as_mut().unwrap().last_step.as_mut();
    step.unwrap().sha256 = hex(&Sha256::digest([0; 20]));
    assert!(
        fits(&copy, 20) && !fits(&copy, 19),
        "its part file is gone, so its checkpoint is of no use"
    );
    std::fs::write(&part, [0; 5]).unwrap();
    assert!(fits(&copy, 15) && !fits(&copy, 14));
    let second = target.path().join("sicherung");
    std::fs::hard_link(&part, &second).unwrap();
    assert!(!fits(&copy, 19), "deleting it would free nothing");
    std::fs::remove_file(second).unwrap();
    std::fs::write(&part, [0; 20]).unwrap();
    assert!(fits(&copy, 0));

    let named = target.path().join("b (2)");
    std::fs::rename(&part, &named).unwrap();
    assert!(fits(&copy, 0), "it got its name already");
    let closing = || Err(FilesError::new(FilesErrorCode::Unsupported, "closing"));
    assert_eq!(
        copy.fits(0, closing).unwrap_err().code,
        FilesErrorCode::Unsupported,
        "a closing vault does not wait, and it is not a lack of room"
    );
    std::fs::write(&named, [1; 20]).unwrap();
    assert!(!fits(&copy, 19), "another file of the same size");

    // The files after it need their room in any case.
    copy.items.push(item("c", 7));
    std::fs::write(&named, [0; 20]).unwrap();
    assert!(fits(&copy, 7) && !fits(&copy, 6));
}
