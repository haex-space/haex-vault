use super::*;

#[test]
fn a_debug_build_waits_as_long_as_the_variable_says() {
    assert_eq!(
        delay_for(true, Some(" 1500 ")),
        Some(Duration::from_millis(1500))
    );
}

#[test]
fn a_release_build_ignores_the_variable() {
    assert_eq!(delay_for(false, Some("1500")), None);
}

#[test]
fn nothing_zero_or_unreadable_asks_for_no_delay() {
    for value in [None, Some(""), Some("0"), Some("soon"), Some("-5")] {
        assert_eq!(delay_for(true, value), None, "{value:?}");
    }
}
