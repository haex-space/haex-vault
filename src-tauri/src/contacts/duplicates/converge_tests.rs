//! Two devices that merge the same group before they sync end with one contact (spec 119 SC-002).

use super::groups::Group;
use super::merge::merge_group;
use crate::contacts::model::{Head, Origin, OriginKind};
use crate::contacts::redirects::MERGED_INTO_KIND;
use crate::contacts::store;
use crate::storage::query::{self, Query};
use crate::sync::test_support::{Device, Member};

fn add_contact(device: &Device, id: &str, created: &str, values: &[(&str, &str, &str)]) {
    let head = Head {
        given_name: Some("Anna".to_owned()),
        family_name: Some("Schmidt".to_owned()),
        ..Head::default()
    };
    let origin = Origin {
        kind: OriginKind::Haex,
        device: "device".to_owned(),
        caller: "user".to_owned(),
        account: None,
    };
    device
        .db()
        .write(|tx| {
            store::insert(tx, id, &head, &origin, created)?;
            for (value_id, kind, text) in values {
                store::insert_value_as(tx, value_id, id, (kind, "home", text), 0)?;
            }
            Ok(())
        })
        .expect("add a contact");
}

fn merge_on(device: &Device, group: &Group, now: &str) {
    device
        .db()
        .write(|tx| merge_group(tx, group, now).map_err(Into::into))
        .expect("merge");
}

/// The contacts and the values of each, as `(contact, kind, value)` sorted.
fn state(device: &Device) -> (Vec<String>, Vec<(String, String, String)>) {
    query::read(device.db(), |r| {
        let contacts = r.query_map(
            "SELECT c.id FROM haex_contacts c \
             WHERE c.id <> '1ce52853-b579-4ffd-b9ef-f27071a414ed' \
               AND NOT EXISTS (SELECT 1 FROM haex_contacts_values v \
                               WHERE v.contact_id = c.id AND v.kind = ?1) \
             ORDER BY c.id",
            &[&MERGED_INTO_KIND],
            |row| row.get::<_, String>(0),
        )?;
        let values = r.query_map(
            "SELECT contact_id, kind, value FROM haex_contacts_values \
             WHERE kind <> ?1 ORDER BY contact_id, kind, value",
            &[&MERGED_INTO_KIND],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        Ok((contacts, values))
    })
    .expect("read")
}

fn redirects(device: &Device) -> Vec<(String, String)> {
    query::read(device.db(), |r| {
        r.query_map(
            "SELECT contact_id, value FROM haex_contacts_values \
             WHERE kind = ?1 ORDER BY contact_id",
            &[&MERGED_INTO_KIND],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    })
    .expect("read redirects")
}

#[test]
fn two_devices_that_merge_the_same_group_end_with_one_contact_and_no_value_twice() {
    let main = Member::genesis();
    let other = Member::join(&main);
    main.add(&other);
    add_contact(
        &main.device,
        "a",
        "2026-12-01",
        &[("va", "phone", "0170 1234567")],
    );
    add_contact(
        &main.device,
        "b",
        "2026-12-02",
        &[
            ("vb1", "phone", "0170 1234567"),
            ("vb2", "email", "anna@example.org"),
        ],
    );
    other.device.pull_from(&main.device);
    let group = Group {
        winner: "a".to_owned(),
        losers: vec!["b".to_owned()],
    };

    merge_on(&main.device, &group, "2026-12-16T10:00:00Z");
    merge_on(&other.device, &group, "2026-12-16T10:00:05Z");
    main.device.pull_from(&other.device);
    other.device.pull_from(&main.device);

    let expected = (
        vec!["a".to_owned()],
        vec![
            (
                "a".to_owned(),
                "email".to_owned(),
                "anna@example.org".to_owned(),
            ),
            (
                "a".to_owned(),
                "phone".to_owned(),
                "0170 1234567".to_owned(),
            ),
        ],
    );
    assert_eq!(
        state(&main.device),
        expected,
        "the device that merged first"
    );
    assert_eq!(
        state(&other.device),
        expected,
        "the device that merged second"
    );
    let expected_redirects = vec![("b".to_owned(), "a".to_owned())];
    assert_eq!(redirects(&main.device), expected_redirects);
    assert_eq!(redirects(&other.device), expected_redirects);
    let positions = |device: &Device| -> Vec<i64> {
        query::read(device.db(), |r| {
            r.query_map(
                "SELECT position FROM haex_contacts_values WHERE contact_id = 'a' ORDER BY id",
                &[],
                |row| row.get::<_, i64>(0),
            )
        })
        .expect("positions")
    };
    assert_eq!(positions(&main.device), positions(&other.device));
}

#[test]
fn a_value_that_arrives_after_its_contact_was_merged_moves_to_the_survivor() {
    let main = Member::genesis();
    let other = Member::join(&main);
    main.add(&other);
    add_contact(&main.device, "a", "2026-12-01", &[]);
    add_contact(&main.device, "b", "2026-12-02", &[]);
    other.device.pull_from(&main.device);

    merge_on(
        &main.device,
        &Group {
            winner: "a".to_owned(),
            losers: vec!["b".to_owned()],
        },
        "2026-12-16T10:00:00Z",
    );
    other.device.pull_from(&main.device);

    other
        .device
        .db()
        .write(|tx| {
            store::insert_value_as(
                tx,
                "late-value",
                "b",
                ("website", "work", "https://example.org/team"),
                0,
            )
            .map_err(Into::into)
        })
        .expect("write the offline value to the merged contact");
    main.device.pull_from(&other.device);
    assert_eq!(
        query::read(main.device.db(), |q| {
            q.query_row(
                "SELECT contact_id FROM haex_contacts_values WHERE id = 'late-value'",
                &[],
                |row| row.get::<_, String>(0),
            )
        })
        .expect("read the late value"),
        Some("b".to_owned())
    );

    main.device
        .db()
        .write(|tx| super::pass::reconcile_redirected_values(tx).map_err(Into::into))
        .expect("reconcile late values");
    assert_eq!(
        query::read(main.device.db(), |q| {
            q.query_row(
                "SELECT contact_id FROM haex_contacts_values WHERE id = 'late-value'",
                &[],
                |row| row.get::<_, String>(0),
            )
        })
        .expect("read the reconciled value"),
        Some("a".to_owned())
    );
}
