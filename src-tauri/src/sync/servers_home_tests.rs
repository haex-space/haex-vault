use super::*;

fn relay(host: &str) -> RelayUrl {
    format!("https://{host}").parse().expect("relay url")
}

#[test]
fn a_limited_endpoint_without_a_home_relay_widens_the_map_after_the_wait() {
    let (old, start) = (vec![relay("old.example.org")], Instant::now());
    let mut watch = HomeWatch::default();

    assert!(!watch.update(start, true, &old, None), "not at once");
    assert!(
        !watch.update(
            start + HOME_MISSING_AFTER - Duration::from_secs(1),
            true,
            &old,
            None
        ),
        "not before the wait is over"
    );
    assert!(
        watch.update(start + HOME_MISSING_AFTER, true, &old, None),
        "after the wait the map is widened"
    );
}

#[test]
fn a_home_relay_ends_the_wait() {
    let (old, start) = (vec![relay("old.example.org")], Instant::now());
    let mut watch = HomeWatch::default();

    watch.update(start, true, &old, None);
    watch.update(
        start + Duration::from_secs(30),
        true,
        &old,
        Some(&relay("old.example.org")),
    );

    assert!(
        !watch.update(start + HOME_MISSING_AFTER, true, &old, None),
        "the wait starts over when the home relay is gone again"
    );
}

#[test]
fn an_endpoint_that_is_not_limited_never_counts_as_missing() {
    let start = Instant::now();
    let mut watch = HomeWatch::default();

    assert!(!watch.update(start, false, &[], None));
    assert!(!watch.update(start + HOME_MISSING_AFTER * 2, false, &[], None));
}

#[test]
fn the_map_goes_back_when_an_old_relay_is_the_home_relay_again() {
    let (old, start) = (vec![relay("old.example.org")], Instant::now());
    let mut watch = HomeWatch::default();
    watch.update(start, true, &old, None);
    assert!(watch.update(start + HOME_MISSING_AFTER, true, &old, None));

    let later = start + HOME_MISSING_AFTER + Duration::from_secs(5);
    assert!(
        watch.update(later, true, &old, Some(&relay("new.example.org"))),
        "a new relay as the home relay keeps the map wide"
    );
    assert!(
        !watch.update(later, true, &old, Some(&relay("old.example.org"))),
        "an old relay as the home relay limits the map again"
    );
}

#[test]
fn a_root_label_dot_does_not_keep_the_map_wide() {
    let (old, start) = (vec![relay("old.example.org")], Instant::now());
    let mut watch = HomeWatch::default();
    watch.update(start, true, &old, None);
    assert!(watch.update(start + HOME_MISSING_AFTER, true, &old, None));

    assert!(
        !watch.update(
            start + HOME_MISSING_AFTER + Duration::from_secs(5),
            true,
            &old,
            Some(&relay("old.example.org.")),
        ),
        "the home relay's fully qualified name matches the stored hostname"
    );
}

#[test]
fn the_state_is_forgotten_when_the_limit_ends() {
    let (old, start) = (vec![relay("old.example.org")], Instant::now());
    let mut watch = HomeWatch::default();
    watch.update(start, true, &old, None);
    assert!(watch.update(start + HOME_MISSING_AFTER, true, &old, None));

    assert!(!watch.update(start + HOME_MISSING_AFTER, false, &old, None));
    assert!(
        !watch.update(start + HOME_MISSING_AFTER, true, &old, None),
        "a new limit starts a new wait"
    );
}

#[test]
fn a_limited_endpoint_is_looked_at_often_and_a_free_one_never() {
    let (old, start) = (vec![relay("old.example.org")], Instant::now());
    let mut watch = HomeWatch::default();
    assert_eq!(watch.pending(start), None);

    watch.update(start, true, &old, Some(&relay("old.example.org")));
    assert_eq!(watch.pending(start), Some(Duration::from_secs(15)));

    watch.update(start, true, &old, None);
    assert_eq!(
        watch.pending(start + Duration::from_secs(50)),
        Some(Duration::from_secs(10)),
        "the end of the wait is not overslept"
    );

    watch.update(start, false, &old, None);
    assert_eq!(watch.pending(start), None);
}
