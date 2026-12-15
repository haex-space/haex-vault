//! What a link connection exchanged to find a direct path, for the diagnostic log (spec 106,
//! FR-009).
//!
//! iroh opens a direct path by trading addresses over the relay path (`add_address`, `reach_out`)
//! and probing them (`path_challenge`, answered by `path_response`). A path that never opens
//! leaves no event, but these counters still say how far it got: whether the other device's
//! addresses arrived, whether probes were sent and whether any came back. Counts only: no address,
//! no key.

use std::time::Duration;

use iroh::endpoint::{ConnectionStats, WeakConnectionHandle};

/// After how long of a link connection its counters are written.
pub(super) const SAMPLE_AFTER: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(40),
    Duration::from_secs(90),
];

/// The line for the counters of `stats`, `elapsed` after the connection, with the open `paths`
/// (`path_kinds`). Each pair is sent / received.
pub(super) fn line(elapsed: Duration, stats: &ConnectionStats, paths: &str) -> String {
    let (tx, rx) = (&stats.frame_tx, &stats.frame_rx);
    format!(
        "sync: link connection after {:.1} s: paths {paths}; sent/received: \
         add_address {}/{}, reach_out {}/{}, path_challenge {}/{}, path_response {}/{}, \
         path_abandon {}/{}, paths_blocked {}/{}",
        elapsed.as_secs_f64(),
        tx.add_address,
        rx.add_address,
        tx.reach_out,
        rx.reach_out,
        tx.path_challenge,
        rx.path_challenge,
        tx.path_response,
        rx.path_response,
        tx.path_abandon,
        rx.path_abandon,
        tx.paths_blocked,
        rx.paths_blocked,
    )
}

/// Writes [`line`] at each of [`SAMPLE_AFTER`] until the connection is gone. Holds a strong
/// `Connection` only while it reads, never across a sleep (iroh's hook docs).
pub(super) async fn sample(weak: WeakConnectionHandle) {
    let started = tokio::time::Instant::now();
    for after in SAMPLE_AFTER {
        tokio::time::sleep_until(started + after).await;
        let Some(conn) = weak.upgrade() else { return };
        let line = line(started.elapsed(), &conn.stats(), &super::path_kinds(&conn));
        drop(conn);
        log::info!("{line}");
    }
}

#[cfg(test)]
#[path = "connections_nat_tests.rs"]
mod tests;
