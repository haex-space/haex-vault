//! A merge leaves the phone's contacts alone (spec 119 FR-011, SC-003): two raw contacts of one
//! phone that became two contacts are one contact after the merge, backed by both, and the next
//! run deletes neither.

use tauri_plugin_haex_android::contacts::Op;

use super::groups::Group;
use super::merge::merge_group;
use crate::contacts::phone::test_rig::Rig;
use crate::contacts::phone::test_support::{name, phone, GOOGLE};
use crate::contacts::phone::Mode;

#[test]
fn two_raw_contacts_merged_into_one_contact_stay_on_the_phone_and_the_run_deletes_nothing() {
    let rig = Rig::new();
    let first = rig.book.add(
        GOOGLE,
        vec![name("Anna", "Schmidt"), phone("0170 1234567", 2)],
    );
    let second = rig.book.add(
        GOOGLE,
        vec![name("Anna", "Schmidt"), phone("+49 170 1234567", 2)],
    );
    rig.start();
    let before = rig.headers();
    assert_eq!(before.len(), 2, "one contact per raw contact: {before:?}");
    let mut ids: Vec<String> = before.iter().map(|header| header.id.clone()).collect();
    ids.sort();
    let group = Group {
        winner: ids[0].clone(),
        losers: vec![ids[1].clone()],
    };
    let ops_before = rig.book.ops().len();

    rig.vault
        .db
        .write_blocking(move |tx| {
            merge_group(tx, &group, "2026-12-16T10:00:00Z").map_err(Into::into)
        })
        .expect("merge");
    rig.run(Mode::Normal).expect("the next run");

    assert_eq!(rig.headers().len(), 1);
    let links = rig.links();
    assert_eq!(links.len(), 2, "both raw contacts stay linked");
    assert!(
        links.iter().all(|link| link.contact_id == ids[0]),
        "{links:?}"
    );
    assert_eq!(
        rig.book.live().len(),
        2,
        "the phone keeps both raw contacts"
    );
    assert!(rig.book.raw(first).is_some() && rig.book.raw(second).is_some());
    assert!(
        !rig.book.values(second, "Phone").is_empty() && !rig.book.values(first, "Phone").is_empty(),
        "each raw contact keeps its number"
    );
    let deleted = rig.book.ops()[ops_before..]
        .iter()
        .filter(|op| matches!(op, Op::DeleteRaw { .. } | Op::DeleteData { .. }))
        .count();
    assert_eq!(deleted, 0, "the run deletes nothing on the phone");
}
