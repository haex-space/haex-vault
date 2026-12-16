use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use super::*;

#[test]
fn reports_the_deadline_it_was_built_with() {
    let deadline = Instant::now() + Duration::from_secs(10);
    let clock = InvocationClock::new(deadline);
    assert_eq!(clock.deadline(), deadline);
}

#[test]
fn remaining_counts_down_to_the_deadline() {
    let clock = InvocationClock::new(Instant::now() + Duration::from_secs(10));
    let left = clock.remaining();
    assert!(left > Duration::from_secs(9) && left <= Duration::from_secs(10));
}

#[test]
fn a_deadline_in_the_past_is_expired_with_nothing_remaining() {
    let past = Instant::now() - Duration::from_millis(5);
    let clock = InvocationClock::new(past);
    assert!(clock.expired());
    assert_eq!(clock.remaining(), Duration::ZERO);
    assert_eq!(clock.deadline(), past);
}

#[test]
fn expired_is_false_before_and_true_after() {
    let clock = InvocationClock::new(Instant::now() + Duration::from_millis(60));
    assert!(!clock.expired());
    thread::sleep(Duration::from_millis(90));
    assert!(clock.expired());
}

#[test]
fn extend_moves_the_deadline_by_exactly_the_amount() {
    let deadline = Instant::now() + Duration::from_secs(10);
    let clock = InvocationClock::new(deadline);
    clock.extend(Duration::from_secs(3));
    assert_eq!(clock.deadline(), deadline + Duration::from_secs(3));
    clock.extend(Duration::from_millis(250));
    assert_eq!(
        clock.deadline(),
        deadline + Duration::from_secs(3) + Duration::from_millis(250)
    );
}

#[test]
fn extending_an_expired_clock_revives_it() {
    let clock = InvocationClock::new(Instant::now() - Duration::from_millis(1));
    assert!(clock.expired());
    clock.extend(Duration::from_secs(5));
    assert!(!clock.expired());
}

#[test]
fn every_clone_of_the_arc_sees_an_extension() {
    let clock = Arc::new(InvocationClock::new(
        Instant::now() + Duration::from_secs(10),
    ));
    let other = Arc::clone(&clock);
    let before = other.deadline();
    clock.extend(Duration::from_secs(2));
    assert_eq!(other.deadline(), before + Duration::from_secs(2));
}

#[test]
fn readers_never_see_the_deadline_move_backwards() {
    let clock = Arc::new(InvocationClock::new(
        Instant::now() + Duration::from_secs(10),
    ));
    let writer = {
        let clock = Arc::clone(&clock);
        thread::spawn(move || {
            for _ in 0..2_000 {
                clock.extend(Duration::from_micros(10));
            }
        })
    };
    let readers: Vec<_> = (0..2)
        .map(|_| {
            let clock = Arc::clone(&clock);
            thread::spawn(move || {
                let mut last = clock.deadline();
                for _ in 0..2_000 {
                    let now = clock.deadline();
                    assert!(now >= last, "the deadline moved backwards");
                    last = now;
                }
            })
        })
        .collect();
    writer.join().expect("writer");
    for reader in readers {
        reader.join().expect("reader");
    }
}
