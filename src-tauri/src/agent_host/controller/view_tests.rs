use serde_json::json;

use super::{Apply, Item, View};

fn item(seq: u64) -> Item {
    Item {
        seq,
        kind: "step".to_owned(),
        body: json!({ "n": seq }),
    }
}

fn numbers(view: &View, session: &str) -> Vec<u64> {
    view.events(session).iter().map(|item| item.seq).collect()
}

const S: &str = "session-a";

#[test]
fn apply_says_applied_duplicate_or_gap() {
    let mut view = View::default();
    assert_eq!(view.apply_event(S, item(1)), Apply::Applied);
    assert_eq!(view.apply_event(S, item(2)), Apply::Applied);
    assert_eq!(view.apply_event(S, item(2)), Apply::Duplicate);
    assert_eq!(view.apply_event(S, item(1)), Apply::Duplicate);
    assert_eq!(view.apply_event(S, item(5)), Apply::Gap { from: 3, to: 4 });
    assert_eq!(view.apply_event(S, item(5)), Apply::Duplicate, "buffered");
    assert_eq!(numbers(&view, S), [1, 2], "nothing after a gap is applied");
}

#[test]
fn a_gap_asks_for_the_missing_range_and_the_buffered_events_follow_once_it_is_filled() {
    let mut view = View::default();
    view.apply_event(S, item(1));
    assert_eq!(view.apply_event(S, item(4)), Apply::Gap { from: 2, to: 3 });
    assert_eq!(view.apply_event(S, item(5)), Apply::Gap { from: 2, to: 3 });
    assert_eq!(view.apply_event(S, item(2)), Apply::Applied);
    assert_eq!(numbers(&view, S), [1, 2], "3 is still missing");
    assert_eq!(view.apply_event(S, item(3)), Apply::Applied);
    assert_eq!(numbers(&view, S), [1, 2, 3, 4, 5], "in order");
    assert_eq!(view.last_applied(S), 5);
}

#[test]
fn events_carried_in_a_history_result_apply_by_their_own_numbers() {
    let mut view = View::default();
    view.apply_event(S, item(1));
    // A live event arrives first, then the events of the history result, as the controller
    // applies them: the original numbers, not the numbers of the result that carried them.
    assert_eq!(view.apply_event(S, item(4)), Apply::Gap { from: 2, to: 3 });
    for seq in [2, 3, 4] {
        view.apply_event(S, item(seq));
    }
    assert_eq!(numbers(&view, S), [1, 2, 3, 4]);
}

#[test]
fn a_result_gap_is_found_and_the_returned_results_fill_it_by_original_sequence() {
    let mut view = View::default();
    assert_eq!(view.apply_result(item(1)), Apply::Applied);
    assert_eq!(view.apply_result(item(4)), Apply::Gap { from: 2, to: 3 });
    assert_eq!(view.last_result(), 1);
    // `resultHistory` returns 2 and 3 with their original numbers.
    assert_eq!(view.apply_result(item(2)), Apply::Applied);
    assert_eq!(view.apply_result(item(3)), Apply::Applied);
    assert_eq!(view.last_result(), 4, "4 was buffered and follows");
    let all: Vec<u64> = view.results().iter().map(|r| r.seq).collect();
    assert_eq!(all, [1, 2, 3, 4]);
}

#[test]
fn the_list_of_a_session_is_its_events_in_order_and_sessions_stay_apart() {
    let mut view = View::default();
    view.apply_event("a", item(1));
    view.apply_event("b", item(1));
    view.apply_event("a", item(2));
    assert_eq!(numbers(&view, "a"), [1, 2]);
    assert_eq!(numbers(&view, "b"), [1]);
    assert!(view.events("never seen").is_empty());
    assert_eq!(view.last_applied("never seen"), 0);
    // A control result does not count as an event of a session.
    view.apply_result(item(1));
    assert_eq!(numbers(&view, "a"), [1, 2]);
}

#[test]
fn the_buffer_is_bounded_and_a_dropped_event_comes_with_the_repair() {
    let mut view = View::new(2);
    view.apply_event(S, item(1));
    assert!(matches!(view.apply_event(S, item(3)), Apply::Gap { .. }));
    assert!(matches!(view.apply_event(S, item(4)), Apply::Gap { .. }));
    // The buffer holds 3 and 4: 5 does not fit and is dropped, but the gap is still named.
    assert!(matches!(
        view.apply_event(S, item(5)),
        Apply::Gap { from: 2, to: 2 }
    ));
    assert_eq!(view.apply_event(S, item(2)), Apply::Applied);
    assert_eq!(numbers(&view, S), [1, 2, 3, 4]);
    // 5 was dropped, so it arrives again like a new one.
    assert_eq!(view.apply_event(S, item(5)), Apply::Applied);
    assert_eq!(view.last_applied(S), 5);
}
