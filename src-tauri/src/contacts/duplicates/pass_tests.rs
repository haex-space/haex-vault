use super::*;
use crate::contacts::access::Caller;
use crate::contacts::service::test_support::{person, test_vault, value, TestVault};

const NOW: &str = "2026-12-16T10:00:00Z";

async fn make(vault: &TestVault, given: &str, family: &str, number: &str) -> String {
    vault
        .service
        .create(
            &Caller::User,
            &[],
            person(given, family, vec![value("phone", "mobile", number)]),
        )
        .await
        .expect("create")
        .id
}

async fn overview_of(vault: &TestVault) -> Overview {
    vault
        .db
        .read(|q| overview(q).map_err(Into::into))
        .await
        .expect("overview")
}

async fn names(vault: &TestVault) -> Vec<String> {
    let mut names: Vec<String> = vault
        .db
        .read(|q| store::headers(q).map_err(Into::into))
        .await
        .expect("headers")
        .into_iter()
        .filter(|header| !header.is_self)
        .map(|header| header.name)
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn the_overview_lists_the_groups_and_the_pairs_and_leaves_the_own_contact_out() {
    let vault = test_vault();
    make(&vault, "Anna", "Schmidt", "0170 1234567").await;
    make(&vault, "Anna", "Schmidt", "+49 170 1234567").await;
    make(&vault, "Ben", "Meyer", "0171 7654321").await;
    make(&vault, "Ben", "Meyer", "0172 1111111").await;

    let overview = overview_of(&vault).await;

    assert_eq!(overview.clear.len(), 1);
    assert_eq!(overview.clear[0].winner.name, "Anna Schmidt");
    assert_eq!(overview.clear[0].losers.len(), 1);
    assert_eq!(overview.uncertain.len(), 1);
    assert_eq!(overview.uncertain[0].first.name, "Ben Meyer");
    assert!(!overview.held_back);
}

#[tokio::test]
async fn the_automatic_pass_merges_the_clear_groups_and_asks_about_the_rest() {
    let vault = test_vault();
    make(&vault, "Anna", "Schmidt", "0170 1234567").await;
    make(&vault, "Anna", "Schmidt", "+49 170 1234567").await;
    make(&vault, "Ben", "Meyer", "0171 7654321").await;
    make(&vault, "Ben", "Meyer", "0172 1111111").await;

    let merged = automatic(&vault.db, NOW).await.expect("pass");

    assert_eq!(merged, 1);
    assert_eq!(
        names(&vault).await,
        vec!["Anna Schmidt", "Ben Meyer", "Ben Meyer"]
    );
    assert_eq!(overview_of(&vault).await.uncertain.len(), 1);
}

#[tokio::test]
async fn a_pass_that_would_merge_many_waits_for_the_person() {
    let vault = test_vault();
    for index in 0..12 {
        let number = format!("0170 {index:07}");
        make(&vault, "Kontakt", &format!("Nummer{index}"), &number).await;
        make(&vault, "Kontakt", &format!("Nummer{index}"), &number).await;
    }

    assert!(overview_of(&vault).await.held_back);
    assert_eq!(automatic(&vault.db, NOW).await.expect("pass"), 0);
    assert_eq!(names(&vault).await.len(), 24, "nothing merged on its own");

    let groups: Vec<(String, Vec<String>)> = overview_of(&vault)
        .await
        .clear
        .iter()
        .map(|group| {
            (
                group.winner.id.clone(),
                group.losers.iter().map(|loser| loser.id.clone()).collect(),
            )
        })
        .collect();
    let merged = merge_selected(&vault.db, groups, vec![], vec![], NOW)
        .await
        .expect("confirmed");
    assert_eq!(merged, 12);
    assert_eq!(names(&vault).await.len(), 12);
}

#[tokio::test]
async fn the_same_number_of_duplicates_in_a_big_address_book_merges_on_its_own() {
    let vault = test_vault();
    for index in 0..12 {
        let number = format!("0170 {index:07}");
        make(&vault, "Kontakt", &format!("Nummer{index}"), &number).await;
        make(&vault, "Kontakt", &format!("Nummer{index}"), &number).await;
    }
    for index in 0..150 {
        make(
            &vault,
            "Einzel",
            &format!("Person{index}"),
            &format!("0151 {index:07}"),
        )
        .await;
    }

    assert!(!overview_of(&vault).await.held_back);
    assert_eq!(automatic(&vault.db, NOW).await.expect("pass"), 12);
}

#[tokio::test]
async fn a_pair_kept_apart_is_not_offered_until_a_contact_changes() {
    let vault = test_vault();
    let a = make(&vault, "Ben", "Meyer", "0171 7654321").await;
    let b = make(&vault, "Ben", "Meyer", "0172 1111111").await;
    let pair = Pair::of(&a, &b);

    keep_apart(&vault.db, pair.clone(), NOW)
        .await
        .expect("keep");
    assert!(overview_of(&vault).await.uncertain.is_empty());

    vault
        .db
        .write({
            let b = b.clone();
            move |tx| {
                tx.execute(
                    "INSERT INTO haex_contacts_values (id, contact_id, kind, label, value, position) \
                     VALUES ('new-number', ?1, 'phone', 'work', '0173 2222222', 1)",
                    haex_crdt::rusqlite::params![b],
                )?;
                Ok(())
            }
        })
        .await
        .expect("a new number");
    assert_eq!(
        overview_of(&vault).await.uncertain.len(),
        1,
        "offered again"
    );
}

#[tokio::test]
async fn the_person_can_merge_an_uncertain_pair() {
    let vault = test_vault();
    let a = make(&vault, "Ben", "Meyer", "0171 7654321").await;
    let b = make(&vault, "Ben", "Meyer", "0172 1111111").await;

    let merged = merge_selected(&vault.db, vec![], vec![Pair::of(&a, &b)], vec![], NOW)
        .await
        .expect("merge");

    assert_eq!(merged, 1);
    let remaining = names(&vault).await;
    assert_eq!(remaining, vec!["Ben Meyer"]);
}

#[test]
fn the_limit_is_more_than_ten_and_more_than_a_tenth() {
    assert!(!held_back(115, 10));
    assert!(held_back(115, 57));
    assert!(held_back(24, 11));
    assert!(!held_back(500, 40));
    assert!(held_back(100, 11));
}

#[tokio::test]
async fn a_phone_linked_to_few_contacts_lowers_what_the_pass_may_merge() {
    let vault = test_vault();
    let phone = crate::contacts::service::test_support::add_phone(&vault, "Pixel", true, vec![]);
    let mut linked = Vec::new();
    for index in 0..12 {
        let number = format!("0170 {index:07}");
        linked.push(make(&vault, "Kontakt", &format!("Nummer{index}"), &number).await);
        linked.push(make(&vault, "Kontakt", &format!("Nummer{index}"), &number).await);
    }
    for index in 0..150 {
        make(
            &vault,
            "Einzel",
            &format!("Person{index}"),
            &format!("0151 {index:07}"),
        )
        .await;
    }
    assert!(
        !overview_of(&vault).await.held_back,
        "12 of 174 contacts is under a tenth"
    );

    for (raw, contact) in linked.iter().enumerate() {
        let (phone, contact, id) = (phone.clone(), contact.clone(), format!("link-{raw}"));
        vault
            .db
            .write_blocking(move |tx| {
                tx.execute(
                    "INSERT INTO haex_contacts_phone_links (id, vault_device_uuid, contact_id, \
                     raw_contact_id, lookup_key, account_type, account_name, source_id, version, \
                     read_only, base, photo_base) \
                     VALUES (?1, ?2, ?3, ?4, 'lk', 'com.google', 'a@example.org', NULL, 1, 0, '{}', NULL)",
                    haex_crdt::rusqlite::params![id, phone, contact, raw as i64],
                )?;
                Ok(())
            })
            .expect("link");
    }

    assert!(
        overview_of(&vault).await.held_back,
        "the phone knows 24 contacts and 12 of them would merge away"
    );
    assert_eq!(automatic(&vault.db, NOW).await.expect("pass"), 0);
}

/// Two contacts that match clearly and whose notes do not fit into one.
async fn make_unmergeable(vault: &TestVault) -> (String, String) {
    let mut ids = Vec::new();
    for letter in ["a", "b"] {
        let mut input = person(
            "Cora",
            "Long",
            vec![value("phone", "mobile", "0173 5555555")],
        );
        input.head.note = Some(letter.repeat(40 * 1024));
        ids.push(
            vault
                .service
                .create(&Caller::User, &[], input)
                .await
                .expect("create")
                .id,
        );
    }
    (ids[0].clone(), ids[1].clone())
}

#[tokio::test]
async fn a_group_that_cannot_merge_does_not_block_the_others() {
    let vault = test_vault();
    make(&vault, "Anna", "Schmidt", "0170 1234567").await;
    make(&vault, "Anna", "Schmidt", "+49 170 1234567").await;
    let (first, second) = make_unmergeable(&vault).await;

    let overview = overview_of(&vault).await;
    assert_eq!(overview.clear.len(), 1);
    assert_eq!(overview.uncertain.len(), 1, "the person is asked");
    assert_eq!(automatic(&vault.db, NOW).await.expect("pass"), 1);
    assert_eq!(
        names(&vault).await,
        vec!["Anna Schmidt", "Cora Long", "Cora Long"]
    );

    make(&vault, "Ben", "Meyer", "0171 7654321").await;
    make(&vault, "Ben", "Meyer", "0171 7654321").await;
    let selected = overview_of(&vault)
        .await
        .clear
        .into_iter()
        .map(|group| {
            let losers = group.losers.into_iter().map(|loser| loser.id).collect();
            (group.winner.id, losers)
        })
        .collect();
    let pair = Pair::of(&first, &second);
    let merged = merge_selected(&vault.db, selected, vec![pair], vec![], NOW)
        .await
        .expect("the others merge");
    assert_eq!(merged, 1);
}
