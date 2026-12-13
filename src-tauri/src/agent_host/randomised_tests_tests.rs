//! Small deterministic edge cases for the randomized scenarios.

use super::offline_window;

#[test]
fn an_offline_window_never_covers_the_initial_connection() {
    let now = 1_800_000_000_000;
    let (from, to) = offline_window(now, 0, 0);
    assert!(from > now);
    assert!(to > from);
}
