//! The raw directory of an encrypted folder on the serving device (spec 048 FR-050): no other
//! device, contact or agent sees, reads or changes it, under any spelling or through a link.

use crate::files::peer::client::PeerLink;
use crate::files::peer::test_support::{own_pair, store_card, Device};
use crate::files::peer::wire::{Caller, Expected, FailCode, Op, Reply};
use crate::files::share::{FileShareItemKind, FileShareLevel};
use crate::sync::test_support::Member;

const RAW: &str = "abcdefghijklmnopqrstuvwxyz.hxef";

/// Every kind of request that names a path, on `raw` (a directory) and on a file in it.
fn requests(share: Option<&str>, base: &str) -> Vec<Op> {
    let share = share.map(str::to_owned);
    let raw = format!("{base}/{RAW}");
    let inner = format!("{raw}/h");
    let spelled = format!("{base}/{}/h", RAW.to_ascii_uppercase());
    let beside = format!("{base}/a.txt");
    vec![
        Op::ListDir {
            share: share.clone(),
            path: raw.clone(),
            max: 10,
        },
        Op::ListDirParts {
            share: share.clone(),
            path: raw.clone(),
            max: 10,
        },
        Op::Stat {
            share: share.clone(),
            path: inner.clone(),
        },
        Op::Stat {
            share: share.clone(),
            path: spelled,
        },
        Op::Read {
            share: share.clone(),
            path: inner.clone(),
            start: 0,
            len: 4,
        },
        Op::ReadVersion {
            share: share.clone(),
            path: inner.clone(),
            start: 0,
            len: 4,
            expected: None,
        },
        Op::BeginUpload {
            share: share.clone(),
            path: format!("{raw}/new"),
            expected: Expected::Absent,
        },
        Op::CreateFolder {
            share: share.clone(),
            path: format!("{raw}/new"),
        },
        Op::Move {
            share: share.clone(),
            from: inner.clone(),
            to: format!("{base}/out"),
        },
        Op::Move {
            share: share.clone(),
            from: beside,
            to: format!("{raw}/a.txt"),
        },
        Op::Delete {
            share: share.clone(),
            path: inner,
        },
        Op::Delete {
            share: share.clone(),
            path: raw.clone(),
        },
        Op::Watch { share, path: raw },
    ]
}

/// Refuses every request on the raw directory and lists `base` without it.
async fn kept_out(device: &Device, link: &PeerLink, share: Option<&str>, base: &str) {
    for caller in [Caller::User, Caller::Agent] {
        for op in requests(share, base) {
            let (reply, _) = link.ask(caller, op.clone()).await.expect("answer");
            assert_eq!(reply, Reply::Failed(FailCode::Refused), "{op:?}");
        }
        let list = Op::ListDir {
            share: share.map(str::to_owned),
            path: if base.is_empty() {
                "/".to_owned()
            } else {
                base.to_owned()
            },
            max: 100,
        };
        let (reply, _) = link.ask(caller, list).await.expect("answer");
        let Reply::Entries(entries) = reply else {
            panic!("a listing, got {reply:?}");
        };
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["a.txt"]);
    }
    let head = device.root().join("Docs").join(RAW).join("h");
    assert_eq!(std::fs::read(head).expect("untouched"), b"head");
}

fn fill(device: &Device) {
    device.write(&format!("Docs/{RAW}/h"), b"head");
    device.write("Docs/a.txt", b"a");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_own_device_never_reaches_the_raw_objects() {
    let (main, linked) = own_pair().await;
    fill(&main);
    let link = linked.link_to(&main).await.expect("link");
    let docs = crate::files::peer::serve::roots::window_of(&main.root().join("Docs"));
    kept_out(&main, &link, None, &docs).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_contact_who_may_write_never_reaches_the_raw_objects() {
    let anna = Device::of(Member::genesis()).await;
    let ben = Device::of(Member::genesis()).await;
    store_card(&anna, &ben).await;
    store_card(&ben, &anna).await;
    fill(&anna);
    let share = anna.share(&anna.root().join("Docs"), FileShareItemKind::Folder, "Docs");
    anna.grant(&share, ben.member.vault, FileShareLevel::ReadWrite);
    let link = ben.link_to(&anna).await.expect("link");
    kept_out(&anna, &link, Some(&share), "").await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_link_into_the_raw_directory_is_refused() {
    let (main, linked) = own_pair().await;
    fill(&main);
    let docs = main.root().join("Docs");
    std::os::unix::fs::symlink(docs.join(RAW), docs.join("shortcut")).expect("link");
    let link = linked.link_to(&main).await.expect("link");
    let op = Op::Stat {
        share: None,
        path: format!("{}/shortcut/h", docs.to_string_lossy()),
    };
    let (reply, _) = link.ask(Caller::User, op).await.expect("answer");
    assert!(
        matches!(reply, Reply::Failed(FailCode::Refused | FailCode::NotFound)),
        "{reply:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_folder_above_the_raw_objects_is_not_deleted() {
    let (main, linked) = own_pair().await;
    main.write(&format!("Fotos/Privat/{RAW}/h"), b"head");
    let link = linked.link_to(&main).await.expect("link");
    let above = crate::files::peer::serve::roots::window_of(&main.root().join("Fotos"));
    for path in [above.clone(), format!("{above}/Privat")] {
        let op = Op::Delete { share: None, path };
        let (reply, _) = link.ask(Caller::User, op.clone()).await.expect("answer");
        assert_eq!(reply, Reply::Failed(FailCode::Refused), "{op:?}");
    }
    let head = main.root().join("Fotos/Privat").join(RAW).join("h");
    assert_eq!(std::fs::read(head).expect("untouched"), b"head");
}
