//! The manual clock (tasks T011): it moves forwards and back, and the clock it hands out follows it.

use super::*;

#[test]
fn it_starts_where_it_is_told_and_moves_forwards_and_back() {
    let clock = ManualClock::new(1_000);
    assert_eq!(clock.now(), 1_000);
    clock.advance(500);
    assert_eq!(clock.now(), 1_500);
    clock.advance(-700);
    assert_eq!(clock.now(), 800);
    clock.set(42);
    assert_eq!(clock.now(), 42);
}

#[test]
fn the_clock_it_hands_out_follows_it_live_and_clones_share_one_time() {
    let clock = ManualClock::new(10);
    let handed_out = clock.clock();
    let clone = clock.clone();
    assert_eq!(handed_out(), 10);
    clone.advance(5);
    assert_eq!(handed_out(), 15);
    assert_eq!(clock.now(), 15);
    clock.set(-3);
    assert_eq!(handed_out(), -3);
}
