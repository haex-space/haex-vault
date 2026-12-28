//! A folder whose entries do not fit into one head (spec 056 SC-001): in parts for a requester that
//! knows them, `TooLarge` rather than silence for an older one.

use std::sync::Arc;

use super::super::storage::within;
use super::{parts_of, PART_ROOM};
use crate::files::peer::client::PeerLink;
use crate::files::peer::store::{peer_access, PeerStore};
use crate::files::peer::test_support::{own_pair, store_card, Device, Fixed};
use crate::files::peer::wire::{
    Caller, FailCode, Op, Reply, WireEntry, WireKind, HEAD_LIMIT, LIST_PARTS,
};
use crate::files::share::{FileShareItemKind, FileShareLevel};
use crate::files::storage_source::StorageFiles;
use crate::sync::test_support::Member;

/// Enough long names that one head cannot hold them.
const FILES: usize = 2_500;

fn fill(device: &Device) {
    for number in 0..FILES {
        device.write(&format!("Fotos/holiday-photo-{number:05}.jpg"), b"a");
    }
}

/// How many entries the window lists of `path` through `link`.
async fn listed(link: PeerLink, share: Option<&str>, path: &str) -> usize {
    let store = PeerStore::new(Arc::new(Fixed(Arc::new(link))), Caller::User);
    let target = if share.is_some() { "share:x" } else { "peer:x" };
    let files = StorageFiles::new(Arc::new(store), peer_access(target, share));
    files.list(path).await.expect("list").len()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_large_folder_of_an_own_device_is_listed_whole() {
    let (main, linked) = own_pair().await;
    fill(&main);
    let link = linked.link_to(&main).await.expect("link");
    assert_ne!(link.features & LIST_PARTS, 0);
    let folder = crate::files::peer::serve::roots::window_of(&main.root().join("Fotos"));
    assert_eq!(listed(link, None, &folder).await, FILES);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_large_share_is_listed_whole() {
    let anna = Device::of(Member::genesis()).await;
    let ben = Device::of(Member::genesis()).await;
    store_card(&anna, &ben).await;
    store_card(&ben, &anna).await;
    fill(&anna);
    let share = anna.share(
        &anna.root().join("Fotos"),
        FileShareItemKind::Folder,
        "Fotos",
    );
    anna.grant(&share, ben.member.vault, FileShareLevel::Read);
    let link = ben.link_to(&anna).await.expect("link");
    assert_eq!(listed(link, Some(&share), "/").await, FILES);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_requester_is_told_that_the_listing_is_too_large() {
    let (main, linked) = own_pair().await;
    fill(&main);
    let link = linked.link_to(&main).await.expect("link");
    let op = Op::ListDir {
        share: None,
        path: crate::files::peer::serve::roots::window_of(&main.root().join("Fotos")),
        max: 100_000,
    };
    let (reply, _) = link.ask(Caller::User, op).await.expect("an answer");
    assert_eq!(reply, Reply::Failed(FailCode::TooLarge));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_serving_device_is_still_asked_the_old_way() {
    let (main, linked) = own_pair().await;
    main.write("Fotos/a.jpg", b"a");
    let mut link = linked.link_to(&main).await.expect("link");
    link.features = 0;
    let folder = crate::files::peer::serve::roots::window_of(&main.root().join("Fotos"));
    assert_eq!(listed(link, None, &folder).await, 1);
}

#[test]
fn every_part_fits_into_a_head_and_keeps_the_order() {
    let entries: Vec<WireEntry> = (0..3_000)
        .map(|number| WireEntry {
            name: format!("{number:0200}"),
            kind: WireKind::File,
            size: u64::MAX,
            modified_ms: Some(i64::MIN),
            etag: "e".repeat(40),
        })
        .collect();
    let parts = parts_of(entries.clone()).expect("parts");
    assert!(parts.len() > 1);
    for part in &parts {
        let head = postcard::to_stdvec(&Reply::EntriesPart(part.clone())).expect("encode");
        assert!(!part.is_empty() && head.len() <= HEAD_LIMIT);
    }
    assert_eq!(parts.concat(), entries);
    let huge = WireEntry {
        name: "x".repeat(PART_ROOM),
        kind: WireKind::File,
        size: 0,
        modified_ms: None,
        etag: String::new(),
    };
    assert_eq!(parts_of(vec![huge]), Err(FailCode::TooLarge));
}

#[test]
fn a_listing_above_the_asked_count_is_an_error_not_a_cut() {
    let entry = WireEntry {
        name: "a".into(),
        kind: WireKind::File,
        size: 0,
        modified_ms: None,
        etag: String::new(),
    };
    let two = vec![entry.clone(), entry];
    assert_eq!(within(two.clone(), 1).err(), Some(FailCode::TooLarge));
    assert_eq!(within(two, 2).map(|entries| entries.len()), Ok(2));
}
