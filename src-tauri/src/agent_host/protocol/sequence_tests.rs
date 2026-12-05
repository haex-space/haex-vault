//! Sequence numbers (tasks T008): the three streams, the gap rules, the bound on the buffer.

use super::*;

fn strict(capacity: usize) -> Tracker<&'static str> {
    Tracker::new(Mode::Strict, capacity)
}

#[test]
fn items_in_order_are_applied_one_by_one() {
    let mut t = strict(8);
    assert_eq!(t.apply(1, "a"), Arrival::Applied(vec!["a"]));
    assert_eq!(t.apply(2, "b"), Arrival::Applied(vec!["b"]));
    assert_eq!(t.next_expected(), 3);
}

#[test]
fn an_item_applied_before_is_a_duplicate() {
    let mut t = strict(8);
    t.apply(1, "a");
    assert_eq!(t.apply(1, "a"), Arrival::Duplicate);
    t.apply(2, "b");
    assert_eq!(t.apply(1, "a"), Arrival::Duplicate);
    assert_eq!(t.next_expected(), 3);
}

#[test]
fn an_item_ahead_of_a_gap_asks_for_the_missing_range_and_is_kept() {
    let mut t = strict(8);
    t.apply(1, "a");
    assert_eq!(t.apply(3, "c"), Arrival::Gap { from: 2, to: 2 });
    assert_eq!(t.next_expected(), 2);
    // A farther one: the range asked for is the first missing run.
    assert_eq!(t.apply(5, "e"), Arrival::Gap { from: 2, to: 2 });
    // The same buffered item again is a duplicate.
    assert_eq!(t.apply(3, "c"), Arrival::Duplicate);
    // The gap fills: the kept ones follow in order.
    assert_eq!(t.apply(2, "b"), Arrival::Applied(vec!["b", "c"]));
    assert_eq!(t.next_expected(), 4);
    assert_eq!(t.apply(4, "d"), Arrival::Applied(vec!["d", "e"]));
    assert_eq!(t.next_expected(), 6);
}

#[test]
fn a_far_item_asks_for_everything_before_it() {
    let mut t = strict(8);
    assert_eq!(t.apply(4, "d"), Arrival::Gap { from: 1, to: 3 });
}

#[test]
fn the_buffer_is_bounded_and_an_item_that_does_not_fit_is_asked_for_again_later() {
    let mut t = strict(2);
    assert_eq!(t.apply(3, "c"), Arrival::Gap { from: 1, to: 2 });
    assert_eq!(t.apply(4, "d"), Arrival::Gap { from: 1, to: 2 });
    // The buffer is full: 5 is not kept.
    assert_eq!(t.apply(5, "e"), Arrival::Gap { from: 1, to: 2 });
    assert_eq!(t.apply(1, "a"), Arrival::Applied(vec!["a"]));
    assert_eq!(t.apply(2, "b"), Arrival::Applied(vec!["b", "c", "d"]));
    assert_eq!(t.next_expected(), 5);
    // 5 was dropped, so it can arrive again and now applies.
    assert_eq!(t.apply(5, "e"), Arrival::Applied(vec!["e"]));
}

#[test]
fn a_stream_can_resume_after_what_a_controller_already_holds() {
    let mut t: Tracker<&str> = Tracker::resume(Mode::Strict, 8, 8);
    assert_eq!(t.next_expected(), 8);
    assert_eq!(t.apply(7, "g"), Arrival::Duplicate);
    assert_eq!(t.apply(8, "h"), Arrival::Applied(vec!["h"]));
}

#[test]
fn commands_accept_a_gap_and_any_order() {
    let mut t: Tracker<&str> = Tracker::new(Mode::Lenient, 8);
    assert_eq!(t.apply(1, "a"), Arrival::Applied(vec!["a"]));
    assert_eq!(t.apply(5, "e"), Arrival::Applied(vec!["e"]));
    assert_eq!(t.apply(2, "b"), Arrival::Applied(vec!["b"]));
    assert_eq!(t.highest(), 5);
}

#[test]
fn two_senders_on_one_session_do_not_collide() {
    let mut streams: Streams<(u8, &str), &str> = Streams::new(Mode::Strict, 8);
    let (first, second) = ((1u8, "session"), (2u8, "session"));
    assert_eq!(streams.apply(&first, 1, "a1"), Arrival::Applied(vec!["a1"]));
    assert_eq!(
        streams.apply(&second, 1, "b1"),
        Arrival::Applied(vec!["b1"])
    );
    assert_eq!(streams.apply(&first, 1, "a1"), Arrival::Duplicate);
    assert_eq!(
        streams.apply(&second, 3, "b3"),
        Arrival::Gap { from: 2, to: 2 }
    );
    // The other sender's stream is unaffected by that gap.
    assert_eq!(streams.apply(&first, 2, "a2"), Arrival::Applied(vec!["a2"]));
}
