use super::*;

#[test]
fn a_connection_that_exchanged_nothing_says_zero_for_every_counter() {
    let line = line(
        Duration::from_secs(5),
        &ConnectionStats::default(),
        "relay*",
    );

    assert_eq!(
        line,
        "sync: link connection after 5.0 s: paths relay*; sent/received: add_address 0/0, \
         reach_out 0/0, path_challenge 0/0, path_response 0/0, path_abandon 0/0, \
         paths_blocked 0/0"
    );
}

#[test]
fn the_counters_show_where_the_search_for_a_direct_path_stopped() {
    // Probes went out, none was ever answered: the other side never saw them, or its answers
    // never came back.
    let mut stats = ConnectionStats::default();
    stats.frame_tx.add_address = 11;
    stats.frame_rx.add_address = 5;
    stats.frame_tx.path_challenge = 40;

    let line = line(Duration::from_millis(15_250), &stats, "relay*");

    assert!(line.contains("add_address 11/5"), "{line}");
    assert!(line.contains("path_challenge 40/0"), "{line}");
    assert!(line.contains("path_response 0/0"), "{line}");
    assert!(line.contains("after 15.2 s"), "{line}");
}
