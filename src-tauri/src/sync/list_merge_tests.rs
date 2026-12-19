use std::collections::BTreeSet;

use super::*;
use crate::storage::query::{self, Query};
use crate::sync::content_keys;
use crate::sync::removal::remove_device;
use crate::sync::test_support::Member;

const NOW: u64 = 1_000_000;

/// A main device `a`, a copy `b` of its file that enrolled as a second main device, and a
/// linked device `e`. Both main devices hold the same lists.
fn two_mains() -> (Member, Member, Member) {
    let a = Member::genesis();
    let e = Member::join(&a);
    a.add(&e);
    let (b, _) = a.copy_of();
    a.device.pull_from(&b.device);
    (a, b, e)
}

/// Pulls what `from` has and opens the content keys wrapped for `member`, as a session does.
fn catch_up(member: &Member, from: &Member) {
    member.device.pull_from(&from.device);
    member
        .device
        .db()
        .write(|tx| {
            let valid = device_list::valid_lists(&device_list::load_all(tx)?, &member.vault);
            content_keys::unwrap_own_envelopes(tx, &member.keys, &valid)
        })
        .expect("unwrap envelopes");
}

/// Stores every list `from` holds at `member`, as a handshake push does. A pull would not do
/// here: a device the receiver's list removed gets nothing past its limit through, its list
/// included.
fn hand_over_lists(member: &Member, from: &Member) {
    let lists = valid_of(from);
    member
        .device
        .db()
        .write(|tx| {
            for signed in &lists {
                device_list::insert(tx, signed)?;
            }
            Ok(())
        })
        .expect("store lists");
}

fn valid_of(member: &Member) -> Vec<SignedList> {
    query::read(member.device.db(), |r| {
        let valid = device_list::valid_lists(&device_list::load_all(r)?, &member.vault);
        Ok(valid.into_values().collect())
    })
    .expect("read lists")
}

fn top_lists(member: &Member) -> Vec<SignedList> {
    let valid = valid_of(member);
    let top = valid.iter().map(|s| s.list.generation).max();
    valid
        .into_iter()
        .filter(|s| Some(s.list.generation) == top)
        .collect()
}

fn effective_of(member: &Member) -> SignedList {
    query::read(member.device.db(), |r| {
        let valid = device_list::valid_lists(&device_list::load_all(r)?, &member.vault);
        Ok(device_list::effective(&valid).expect("a list").clone())
    })
    .expect("read list")
}

fn merge(member: &Member) -> bool {
    merge_forks(&member.device.replica, &member.keys, member.vault, NOW).expect("merge")
}

fn listed(list: &SignedList) -> BTreeSet<[u8; 32]> {
    list.list.devices.iter().map(|d| d.device_pubkey).collect()
}

/// Every content key generation of the vault that `list`'s device has no envelope for.
fn missing_envelopes(member: &Member, device: &[u8; 32]) -> Vec<Vec<u8>> {
    query::read(member.device.db(), |r| {
        r.query_map(
            "SELECT g.key_id FROM vault_key_generations g WHERE NOT EXISTS \
             (SELECT 1 FROM vault_key_envelopes e WHERE e.key_id = g.key_id AND e.recipient = ?1)",
            haex_crdt::rusqlite::params![device.as_slice()],
            |row| row.get::<_, Vec<u8>>(0),
        )
    })
    .expect("read envelopes")
}

#[test]
fn devices_added_on_both_sides_of_a_fork_end_up_in_the_merged_list() {
    let (a, b, e) = two_mains();
    let f = Member::join(&a);
    let g = Member::join(&b);
    a.add(&f);
    b.add(&g);
    catch_up(&a, &b);
    let forked = top_lists(&a);
    assert_eq!(forked.len(), 2, "both lists of the fork are valid");

    assert!(merge(&a));

    let merged = effective_of(&a);
    assert_eq!(merged.list.generation, forked[0].list.generation + 1);
    assert_eq!(merged.list.issued_by, a.keys.device_pubkey);
    assert_eq!(
        listed(&merged),
        [&a, &b, &e, &f, &g]
            .iter()
            .map(|m| m.keys.device_pubkey)
            .collect(),
        "neither side's new device is lost (FR-043)"
    );
    assert_eq!(top_lists(&a).len(), 1);
    for device in listed(&merged) {
        assert!(
            missing_envelopes(&a, &device).is_empty(),
            "every key generation is wrapped for every listed device (FR-015)"
        );
    }
}

#[test]
fn only_the_effective_lists_removals_carry_into_the_merge() {
    let (a, b, e) = two_mains();
    let f = Member::join(&a);
    a.add(&f);
    remove_device(&b.device.replica, &b.keys, &e.keys.device_pubkey, NOW).expect("remove");
    catch_up(&a, &b);
    let winner = effective_of(&a);
    let e_key = e.keys.device_pubkey;

    assert!(merge(&a));

    let merged = effective_of(&a);
    assert!(listed(&merged).contains(&f.keys.device_pubkey));
    assert_eq!(merged.list.removed, winner.list.removed, "FR-005");
    assert_eq!(
        listed(&merged).contains(&e_key),
        !winner.list.removes(&e_key),
        "a removal of the losing list does not count"
    );
    for device in listed(&merged) {
        assert!(missing_envelopes(&a, &device).is_empty());
    }
}

#[test]
fn a_fork_both_main_devices_merged_is_not_merged_again() {
    let (a, b, _e) = two_mains();
    let f = Member::join(&a);
    let g = Member::join(&b);
    a.add(&f);
    b.add(&g);
    catch_up(&a, &b);
    catch_up(&b, &a);

    assert!(merge(&a));
    assert!(merge(&b));
    catch_up(&a, &b);
    catch_up(&b, &a);
    assert_eq!(top_lists(&a).len(), 2, "each main device published one");

    assert!(!merge(&a), "the two merged lists say the same");
    assert!(!merge(&b));
    assert_eq!(effective_of(&a).hash, effective_of(&b).hash);
}

#[test]
fn nothing_is_merged_without_a_fork_or_on_a_linked_device() {
    let (a, b, e) = two_mains();
    assert!(!merge(&a), "one list, nothing to merge");

    let f = Member::join(&a);
    let g = Member::join(&b);
    a.add(&f);
    b.add(&g);
    catch_up(&e, &a);
    catch_up(&e, &b);
    assert_eq!(top_lists(&e).len(), 2);
    assert!(!merge(&e), "a linked device has no vault secret");
}

#[test]
fn a_main_device_the_effective_list_removed_does_not_merge() {
    let (a, b, _e) = two_mains();
    remove_device(&a.device.replica, &a.keys, &b.keys.device_pubkey, NOW).expect("a removes b");
    remove_device(&b.device.replica, &b.keys, &a.keys.device_pubkey, NOW).expect("b removes a");
    hand_over_lists(&a, &b);
    hand_over_lists(&b, &a);
    assert_eq!(top_lists(&a).len(), 2, "both lists of the fork are valid");
    let winner = effective_of(&a);
    let (kept, gone) = if winner.list.removes(&b.keys.device_pubkey) {
        (&a, &b)
    } else {
        (&b, &a)
    };

    assert!(!merge(gone), "a removed main device publishes nothing");
    assert!(merge(kept));

    let merged = effective_of(kept);
    assert_eq!(
        merged
            .list
            .devices
            .iter()
            .filter(|d| d.role == device_list::Role::Main)
            .map(|d| d.device_pubkey)
            .collect::<Vec<_>>(),
        vec![kept.keys.device_pubkey],
        "exactly one main device stays (SC-013)"
    );
    assert!(merged.list.removes(&gone.keys.device_pubkey));
}
