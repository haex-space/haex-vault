use super::*;
use crate::contacts::duplicates::keys::keys;
use crate::contacts::model::OriginKind;

fn contact(id: &str, created: &str, name: &str, phones: &[&str], emails: &[&str]) -> Candidate {
    Candidate {
        id: id.to_owned(),
        created_at: created.to_owned(),
        origin: OriginKind::Haex,
        keys: keys(Some(name), None, None, phones, emails),
    }
}

const PHONE_A: &str = "+49 170 1234567";
const PHONE_B: &str = "+49 171 7654321";

fn ids(group: &Group) -> (String, Vec<String>) {
    (group.winner.clone(), group.losers.clone())
}

#[test]
fn the_same_name_and_a_same_number_is_a_clear_group_with_the_oldest_as_winner() {
    let found = find_groups(&[
        contact("b", "2026-12-02", "Anna Schmidt", &[PHONE_A], &[]),
        contact("a", "2026-12-01", "Anna Schmidt", &["0170 1234567"], &[]),
    ]);

    assert_eq!(found.clear.len(), 1);
    assert_eq!(ids(&found.clear[0]), ("a".to_owned(), vec!["b".to_owned()]));
    assert!(found.uncertain.is_empty());
}

#[test]
fn the_winner_of_two_equally_old_contacts_is_the_smaller_id() {
    let found = find_groups(&[
        contact("m", "2026-12-01", "Anna Schmidt", &[PHONE_A], &[]),
        contact("c", "2026-12-01", "Anna Schmidt", &[PHONE_A], &[]),
    ]);

    assert_eq!(ids(&found.clear[0]), ("c".to_owned(), vec!["m".to_owned()]));
}

#[test]
fn the_same_name_alone_is_an_uncertain_pair() {
    let found = find_groups(&[
        contact("a", "1", "Anna Schmidt", &[PHONE_A], &[]),
        contact("b", "2", "Anna Schmidt", &[PHONE_B], &[]),
    ]);

    assert!(found.clear.is_empty());
    assert_eq!(found.uncertain, vec![Pair::of("a", "b")]);
}

#[test]
fn a_same_number_alone_is_an_uncertain_pair() {
    let found = find_groups(&[
        contact("a", "1", "Anna Schmidt", &[PHONE_A], &[]),
        contact("b", "2", "Familie Schmidt", &[PHONE_A], &[]),
    ]);

    assert!(found.clear.is_empty());
    assert_eq!(found.uncertain, vec![Pair::of("a", "b")]);
}

#[test]
fn a_same_address_with_the_same_name_is_clear() {
    let found = find_groups(&[
        contact("a", "1", "Ben Meyer", &[], &["Ben@Example.org"]),
        contact("b", "2", "ben  meyer", &[], &["ben@example.org "]),
    ]);

    assert_eq!(found.clear.len(), 1);
}

#[test]
fn nothing_in_common_is_nothing() {
    let found = find_groups(&[
        contact("a", "1", "Anna Schmidt", &[PHONE_A], &[]),
        contact("b", "2", "Ben Meyer", &[PHONE_B], &[]),
    ]);

    assert!(found.clear.is_empty());
    assert!(found.uncertain.is_empty());
}

#[test]
fn three_contacts_that_all_match_each_other_are_questions_because_each_has_two_candidates() {
    let found = find_groups(&[
        contact("c", "3", "Anna Schmidt", &[PHONE_A], &[]),
        contact("a", "1", "Anna Schmidt", &[PHONE_A], &[]),
        contact("b", "2", "Anna Schmidt", &[PHONE_A], &[]),
    ]);

    assert!(found.clear.is_empty(), "{:?}", found.clear);
    assert_eq!(
        found.uncertain,
        vec![Pair::of("a", "b"), Pair::of("a", "c"), Pair::of("b", "c")]
    );
}

#[test]
fn a_chain_where_two_do_not_match_each_other_is_uncertain() {
    // A goes by both name orders and both numbers; B matches A by the first, C by the second,
    // and B and C have nothing in common.
    let mut a = contact("a", "1", "Anna Schmidt", &[PHONE_A, PHONE_B], &[]);
    a.keys.names.insert("schmidt anna".to_owned());
    let b = contact("b", "2", "Anna Schmidt", &[PHONE_A], &[]);
    let c = contact("c", "3", "Schmidt Anna", &[PHONE_B], &[]);

    let found = find_groups(&[a, b, c]);

    assert!(found.clear.is_empty());
    assert_eq!(
        found.uncertain,
        vec![Pair::of("a", "b"), Pair::of("a", "c")]
    );
}

#[test]
fn a_contact_received_as_a_card_is_never_merged_on_its_own() {
    let mut card = contact("b", "2", "Anna Schmidt", &[PHONE_A], &[]);
    card.origin = OriginKind::Card;

    let found = find_groups(&[contact("a", "1", "Anna Schmidt", &[PHONE_A], &[]), card]);

    assert!(found.clear.is_empty());
    assert_eq!(found.uncertain, vec![Pair::of("a", "b")]);
}

#[test]
fn separate_groups_stay_separate_and_an_outsider_is_a_pair() {
    let found = find_groups(&[
        contact("a1", "1", "Anna Schmidt", &[PHONE_A], &[]),
        contact("a2", "2", "Anna Schmidt", &[PHONE_A], &[]),
        contact("b1", "3", "Ben Meyer", &[PHONE_B], &[]),
        contact("b2", "4", "Ben Meyer", &[PHONE_B], &[]),
        contact("x", "5", "Anna Schmidt", &["+49 30 5555555"], &[]),
    ]);

    assert_eq!(found.clear.len(), 2);
    assert!(found.uncertain.contains(&Pair::of("a1", "x")));
    assert!(found.uncertain.contains(&Pair::of("a2", "x")));
}

#[test]
fn a_pair_is_listed_once_whatever_the_order_of_the_input() {
    let one = find_groups(&[
        contact("a", "1", "Anna Schmidt", &[PHONE_A], &[]),
        contact("b", "2", "Anna Schmidt", &[PHONE_B], &[]),
    ]);
    let other = find_groups(&[
        contact("b", "2", "Anna Schmidt", &[PHONE_B], &[]),
        contact("a", "1", "Anna Schmidt", &[PHONE_A], &[]),
    ]);

    assert_eq!(one.uncertain, other.uncertain);
    assert_eq!(one.uncertain.len(), 1);
}
