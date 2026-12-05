//! The seeded generator of the randomised runs (research R11). The same seed gives the same run,
//! so a failure can be repeated.

use super::*;

#[test]
fn the_generator_follows_the_splitmix64_reference_for_seed_zero() {
    let mut rng = Rng::new(0);
    assert_eq!(rng.next_u64(), 0xe220_a839_7b1d_cdaf);
    assert_eq!(rng.next_u64(), 0x6e78_9e6a_a1b9_65f4);
    assert_eq!(rng.next_u64(), 0x06c4_5d18_8009_454f);
}

#[test]
fn the_same_seed_gives_the_same_sequence_and_another_seed_another() {
    let draw = |seed| {
        let mut rng = Rng::new(seed);
        (0..8).map(|_| rng.next_u64()).collect::<Vec<_>>()
    };
    assert_eq!(draw(1_234_567), draw(1_234_567));
    assert_ne!(draw(1_234_567), draw(7_654_321));
}

#[test]
fn below_stays_under_its_bound_and_reaches_every_value() {
    let mut rng = Rng::new(9);
    let mut seen = [false; 3];
    for _ in 0..1_000 {
        let n = rng.below(3);
        assert!(n < 3);
        seen[n as usize] = true;
    }
    assert!(seen.iter().all(|s| *s));
}

#[test]
fn chance_is_never_at_zero_always_at_a_thousand_and_about_half_at_five_hundred() {
    let mut rng = Rng::new(5);
    assert!((0..1_000).all(|_| !rng.chance_per_mille(0)));
    assert!((0..1_000).all(|_| rng.chance_per_mille(1_000)));
    let hits = (0..10_000).filter(|_| rng.chance_per_mille(500)).count();
    assert!((4_500..=5_500).contains(&hits), "{hits} of 10000");
}

#[test]
fn the_seed_comes_from_the_variable_or_the_default() {
    assert_eq!(parse_seed(None, 7), 7);
    assert_eq!(parse_seed(Some("42"), 7), 42);
    assert_eq!(Rng::new(11).seed(), 11);
}

#[test]
#[should_panic(expected = "AGENT_HOST_SEED")]
fn a_seed_that_is_not_a_number_stops_the_run_instead_of_being_ignored() {
    parse_seed(Some("not a number"), 7);
}

#[test]
fn the_failure_message_names_the_variable_and_the_seed() {
    let text = failure_message(31_337);
    assert!(text.contains("AGENT_HOST_SEED=31337"), "{text}");
}
