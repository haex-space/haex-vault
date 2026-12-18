use haex_crdt::rusqlite::params;

use super::*;
use crate::contacts::access::Caller;
use crate::contacts::service::test_support::{
    account, add_phone, person, test_vault, value, TestVault,
};
use crate::storage::query::Query;

pub(super) async fn create(
    vault: &TestVault,
    given: &str,
    family: &str,
    values: Vec<(&str, &str)>,
) -> Contact {
    let values = values
        .into_iter()
        .map(|(kind, text)| value(kind, "home", text))
        .collect();
    vault
        .service
        .create(&Caller::User, &[], person(given, family, values))
        .await
        .expect("create")
}

pub(super) fn group(winner: &Contact, losers: &[&Contact]) -> Group {
    let mut ids: Vec<String> = losers.iter().map(|c| c.id.clone()).collect();
    ids.sort();
    Group {
        winner: winner.id.clone(),
        losers: ids,
    }
}

pub(super) async fn merge(vault: &TestVault, group: Group) {
    vault
        .db
        .write(move |tx| merge_group(tx, &group, "2026-12-16T10:00:00Z").map_err(Into::into))
        .await
        .expect("merge");
}

pub(super) fn load(vault: &TestVault, id: &str) -> Result<Contact> {
    let id = id.to_owned();
    vault
        .db
        .read_blocking(move |q| store::load(q, &id).map_err(Into::into))
        .map_err(|_| HaexError::ContactsNotFound)
}

fn sql(vault: &TestVault, statement: &'static str, args: Vec<String>) {
    vault
        .db
        .write_blocking(move |tx| {
            let args: Vec<&dyn haex_crdt::rusqlite::ToSql> = args
                .iter()
                .map(|a| a as &dyn haex_crdt::rusqlite::ToSql)
                .collect();
            tx.execute(statement, args.as_slice())?;
            Ok(())
        })
        .expect("statement");
}

fn count(vault: &TestVault, query: &'static str, arg: &str) -> i64 {
    let arg = arg.to_owned();
    vault
        .db
        .read_blocking(move |q| {
            q.query_row(query, params![arg], |r| r.get::<_, i64>(0))
                .map(Option::unwrap_or_default)
        })
        .expect("count")
}

fn texts(contact: &Contact, kind: &str) -> Vec<String> {
    contact
        .values
        .iter()
        .filter(|value| value.kind == kind)
        .map(|value| value.value.clone())
        .collect()
}

#[tokio::test]
async fn the_values_of_the_loser_the_winner_lacks_move_over_and_equal_ones_stay_single() {
    let vault = test_vault();
    let winner = create(
        &vault,
        "Anna",
        "Schmidt",
        vec![("phone", "+49 170 1234567"), ("email", "anna@example.org")],
    )
    .await;
    let loser = create(
        &vault,
        "Anna",
        "Schmidt",
        vec![
            ("phone", "0170 1234567"),
            ("phone", "030 5550101"),
            ("email", "ANNA@example.org"),
            ("website", "https://anna.example"),
        ],
    )
    .await;

    merge(&vault, group(&winner, &[&loser])).await;

    let merged = load(&vault, &winner.id).expect("the winner stays");
    assert_eq!(
        texts(&merged, "phone"),
        vec!["+49 170 1234567", "030 5550101"]
    );
    assert_eq!(texts(&merged, "email"), vec!["anna@example.org"]);
    assert_eq!(texts(&merged, "website"), vec!["https://anna.example"]);
    let positions: Vec<i64> = merged
        .values
        .iter()
        .filter(|v| v.kind == "phone")
        .map(|v| v.position)
        .collect();
    assert_eq!(positions, vec![0, 1], "behind the winner's own");
    assert!(load(&vault, &loser.id).is_err(), "the loser is gone");
}

#[tokio::test]
async fn an_empty_field_fills_and_a_different_one_goes_into_the_note() {
    let vault = test_vault();
    let winner = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    let loser = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    for (id, column, text) in [
        (&winner.id, "organization", "Acme"),
        (&loser.id, "organization", "Other GmbH"),
        (&loser.id, "job_title", "Chef"),
        (&winner.id, "note", "Kollegin"),
        (&loser.id, "note", "Aus dem Telefon"),
    ] {
        let (id, text) = (id.clone(), text.to_owned());
        vault
            .db
            .write_blocking(move |tx| {
                store::set_head(tx, &id, column, Some(&text)).map_err(Into::into)
            })
            .expect("set");
    }

    merge(&vault, group(&winner, &[&loser])).await;

    let merged = load(&vault, &winner.id).expect("the winner stays");
    assert_eq!(merged.head.organization.as_deref(), Some("Acme"));
    assert_eq!(
        merged.head.job_title.as_deref(),
        Some("Chef"),
        "an empty field fills"
    );
    let note = merged.head.note.expect("a note");
    assert!(note.starts_with("Kollegin"), "{note}");
    assert!(note.contains("Aus dem Telefon"), "{note}");
    assert!(
        note.contains(&format!("organization: Other GmbH (contact {})", loser.id)),
        "the line names the field and the contact: {note}"
    );
}

#[tokio::test]
async fn a_second_pass_over_the_same_loser_adds_nothing_to_the_note() {
    let vault = test_vault();
    let winner = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    let loser = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    for (id, text) in [(&winner.id, "Acme"), (&loser.id, "Other GmbH")] {
        let (id, text) = (id.clone(), text.to_owned());
        vault
            .db
            .write_blocking(move |tx| {
                store::set_head(tx, &id, "organization", Some(&text)).map_err(Into::into)
            })
            .expect("set");
    }
    let from = load(&vault, &loser.id).expect("loser").head;
    merge(&vault, group(&winner, &[&loser])).await;
    let once = load(&vault, &winner.id).expect("winner");

    let (id, loser_id) = (winner.id.clone(), loser.id.clone());
    let head = once.head.clone();
    vault
        .db
        .write_blocking(move |tx| {
            super::fill_head(tx, &id, &loser_id, &head, &from).map_err(Into::into)
        })
        .expect("again");

    let twice = load(&vault, &winner.id).expect("winner");
    assert_eq!(twice.head.note, once.head.note);
    assert_eq!(
        once.head
            .note
            .as_deref()
            .unwrap_or_default()
            .matches("Other GmbH")
            .count(),
        1
    );
}

#[tokio::test]
async fn groups_unite_and_targets_move_to_the_winner() {
    let vault = test_vault();
    let pixel = add_phone(
        &vault,
        "Pixel",
        true,
        vec![account("com.google", "a@example.org")],
    );
    let tablet = add_phone(
        &vault,
        "Tablet",
        true,
        vec![account("com.google", "t@example.org")],
    );
    let winner = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    let loser = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    for (contact, device, name) in [
        (&winner.id, &tablet, "winner@example.org"),
        (&loser.id, &tablet, "loser@example.org"),
        (&loser.id, &pixel, "a@example.org"),
    ] {
        let (contact, device, name) = (contact.clone(), device.clone(), name.to_owned());
        vault
            .db
            .write_blocking(move |tx| {
                targets::set(tx, &contact, &device, ("com.google", &name)).map_err(Into::into)
            })
            .expect("target");
    }

    merge(&vault, group(&winner, &[&loser])).await;

    let merged = load(&vault, &winner.id).expect("the winner stays");
    let mut by_device: Vec<(String, String)> = merged
        .targets
        .iter()
        .map(|t| (t.device.clone(), t.account_name.clone()))
        .collect();
    by_device.sort();
    let mut expected = vec![
        (tablet.clone(), "winner@example.org".to_owned()),
        (pixel.clone(), "a@example.org".to_owned()),
    ];
    expected.sort();
    assert_eq!(
        by_device, expected,
        "the winner's own target stays, the missing one moves"
    );
}

#[tokio::test]
async fn phone_links_and_cards_follow_to_the_winner_under_their_own_ids() {
    let vault = test_vault();
    let pixel = add_phone(
        &vault,
        "Pixel",
        true,
        vec![account("com.google", "a@example.org")],
    );
    let winner = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    let loser = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    sql(
        &vault,
        "INSERT INTO haex_contacts_phone_links (id, vault_device_uuid, contact_id, raw_contact_id, \
         lookup_key, account_type, account_name, source_id, version, read_only, base, photo_base) \
         VALUES ('link-1', ?1, ?2, 7, 'lk', 'com.google', 'a@example.org', NULL, 1, 0, '{}', NULL)",
        vec![pixel.clone(), loser.id.clone()],
    );
    sql(
        &vault,
        "INSERT INTO haex_contacts_cards (hash, vault_pubkey, contact_id, card, issued_at, received_at) \
         VALUES ('card-1', 'pk', ?1, x'00', '1', '1')",
        vec![loser.id.clone()],
    );

    merge(&vault, group(&winner, &[&loser])).await;

    let owner = |table: &'static str, id: &str| -> String {
        let (table, id) = (table, id.to_owned());
        vault
            .db
            .read_blocking(move |q| {
                let key = if table.ends_with("cards") {
                    "hash"
                } else {
                    "id"
                };
                q.query_row(
                    &format!("SELECT contact_id FROM {table} WHERE {key} = ?1"),
                    params![id],
                    |r| r.get::<_, String>(0),
                )
                .map(Option::unwrap_or_default)
            })
            .expect("owner")
    };
    assert_eq!(owner("haex_contacts_phone_links", "link-1"), winner.id);
    assert_eq!(owner("haex_contacts_cards", "card-1"), winner.id);
}

#[tokio::test]
async fn three_losers_merge_in_one_go_and_the_winner_is_stamped() {
    let vault = test_vault();
    let winner = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    let a = create(
        &vault,
        "Anna",
        "Schmidt",
        vec![("phone", "0170 1234567"), ("email", "a1@example.org")],
    )
    .await;
    let b = create(
        &vault,
        "Anna",
        "Schmidt",
        vec![("phone", "0170 1234567"), ("email", "a2@example.org")],
    )
    .await;

    merge(&vault, group(&winner, &[&a, &b])).await;

    let merged = load(&vault, &winner.id).expect("the winner stays");
    let mut emails = texts(&merged, "email");
    emails.sort();
    assert_eq!(emails, vec!["a1@example.org", "a2@example.org"]);
    assert_eq!(merged.updated_at, "2026-12-16T10:00:00Z");
    assert_eq!(
        count(
            &vault,
            "SELECT COUNT(*) FROM haex_contacts WHERE id = ?1",
            &a.id
        ),
        1
    );
    assert_eq!(
        count(
            &vault,
            "SELECT COUNT(*) FROM haex_contacts WHERE id = ?1",
            &b.id
        ),
        1
    );
    assert!(matches!(
        load(&vault, &a.id),
        Err(HaexError::ContactsNotFound)
    ));
    assert!(matches!(
        load(&vault, &b.id),
        Err(HaexError::ContactsNotFound)
    ));
}

#[tokio::test]
async fn a_loser_another_device_merged_already_is_skipped() {
    let vault = test_vault();
    let winner = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    let loser = create(&vault, "Anna", "Schmidt", vec![("email", "a@example.org")]).await;
    let group = group(&winner, &[&loser]);

    merge(&vault, group.clone()).await;
    let after_first = load(&vault, &winner.id).expect("winner");
    merge(&vault, group).await;

    let after_second = load(&vault, &winner.id).expect("winner");
    assert_eq!(after_second.values, after_first.values);
}

#[test]
fn every_table_that_refers_to_a_contact_is_one_the_merge_handles() {
    let vault = test_vault();
    let tables: Vec<String> = vault
        .db
        .read_blocking(|q| {
            q.query_map(
                "SELECT name FROM sqlite_master WHERE type = 'table' \
                 AND (sql LIKE '%REFERENCES haex_contacts(id)%' \
                      OR sql LIKE '%REFERENCES haex_contacts (id)%') ORDER BY name",
                &[],
                |r| r.get::<_, String>(0),
            )
        })
        .expect("foreign keys");

    assert_eq!(
        tables,
        [
            "haex_contacts_cards",
            "haex_contacts_group_members",
            "haex_contacts_phone_issues",
            "haex_contacts_phone_links",
            "haex_contacts_targets",
            "haex_contacts_values",
        ],
        "a table that refers to a contact needs a step in duplicates/merge.rs (spec 119 R1)"
    );
}
