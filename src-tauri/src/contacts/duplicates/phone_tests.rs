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

/// The case of 2026-12-15 (SC-004): a phone's 57 contacts are in the address book, and a second
/// vault brought the same 57 again. The automatic pass asks instead of merging, one confirmation
/// merges all 57 groups, and the next phone run deletes nothing.
#[test]
fn fifty_seven_clear_groups_wait_for_one_confirmation_and_the_phone_loses_nothing() {
    use super::pass::{automatic, merge_selected, overview};
    use crate::contacts::access::Caller;
    use crate::contacts::service::test_support::{person, value};

    const NOW: &str = "2026-12-16T10:00:00Z";
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let rig = Rig::new();
    for index in 0..57 {
        rig.book.add(
            GOOGLE,
            vec![
                name("Kontakt", &format!("Nummer{index}")),
                phone(&format!("0170 {index:07}"), 2),
            ],
        );
    }
    rig.start();
    assert_eq!(rig.headers().iter().filter(|h| !h.is_self).count(), 57);

    // The other vault's copies of the same contacts arrive.
    runtime.block_on(async {
        for index in 0..57 {
            rig.vault
                .service
                .create(
                    &Caller::User,
                    &[],
                    person(
                        "Kontakt",
                        &format!("Nummer{index}"),
                        vec![value("phone", "mobile", &format!("+49 170 {index:07}"))],
                    ),
                )
                .await
                .expect("copy");
        }
    });
    let ops_before = rig.book.ops().len();

    let found = runtime
        .block_on(rig.vault.db.read(|q| overview(q).map_err(Into::into)))
        .expect("overview");
    assert_eq!(found.clear.len(), 57);
    assert!(found.uncertain.is_empty());
    assert!(found.held_back, "57 of 114 contacts is more than the limit");
    assert_eq!(
        runtime
            .block_on(automatic(&rig.vault.db, NOW))
            .expect("pass"),
        0,
        "the automatic pass asks instead of merging"
    );

    let groups = found
        .clear
        .iter()
        .map(|group| {
            (
                group.winner.id.clone(),
                group.losers.iter().map(|loser| loser.id.clone()).collect(),
            )
        })
        .collect();
    let merged = runtime
        .block_on(merge_selected(&rig.vault.db, groups, vec![], vec![], NOW))
        .expect("confirmed");
    assert_eq!(merged, 57);
    rig.run(Mode::Normal).expect("the next run");

    assert_eq!(rig.headers().iter().filter(|h| !h.is_self).count(), 57);
    assert_eq!(rig.book.live().len(), 57, "the phone keeps its 57 contacts");
    let deleted = rig.book.ops()[ops_before..]
        .iter()
        .filter(|op| matches!(op, Op::DeleteRaw { .. } | Op::DeleteData { .. }))
        .count();
    assert_eq!(deleted, 0, "the run deletes nothing on the phone");
    let again = runtime
        .block_on(rig.vault.db.read(|q| overview(q).map_err(Into::into)))
        .expect("overview");
    assert!(again.clear.is_empty() && again.uncertain.is_empty());
}
