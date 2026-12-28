//! How long one browser tool may work (spec 065 FR-030): 30 s, the time it waits for the user not
//! counted. A page whose script never gives way, or that never answers, ends the call this way.

use crate::locks::lock_or_recover;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use tokio::time::Instant;

use crate::chat::tools::native_action::NativeError;

/// The work one tool call may take.
pub const TOOL_LIMIT: Duration = Duration::from_secs(30);

/// How often the budget looks whether the call waits for the user.
const TICK: Duration = Duration::from_millis(250);

/// The waits of a session that are not the page's: open questions, the user having the browser,
/// and steps that bound themselves (starting the browser, following a download).
#[derive(Clone, Default)]
pub(super) struct UserWaits(Arc<Mutex<Clock>>);

/// One such wait; it ends when this is dropped, also with a cancelled future.
pub(super) struct UserWait(Arc<Mutex<Clock>>);

#[derive(Default)]
struct Clock {
    depth: usize,
    since: Option<Instant>,
    paused: Duration,
}
impl UserWaits {
    pub(super) fn begin(&self) -> UserWait {
        let mut clock = lock_or_recover(&self.0);
        if clock.depth == 0 {
            clock.since = Some(Instant::now());
        }
        clock.depth += 1;
        UserWait(Arc::clone(&self.0))
    }
    pub(super) fn any(&self) -> bool {
        lock_or_recover(&self.0).depth > 0
    }
    fn sample(&self) -> (Instant, Duration) {
        let clock = lock_or_recover(&self.0);
        let now = Instant::now();
        (
            now,
            clock.paused + clock.since.map_or(Duration::ZERO, |start| now - start),
        )
    }
}
impl Drop for UserWait {
    fn drop(&mut self) {
        let mut clock = lock_or_recover(&self.0);
        clock.depth -= 1;
        if clock.depth == 0 {
            if let Some(start) = clock.since.take() {
                clock.paused += start.elapsed();
            }
        }
    }
}

pub(super) async fn worked_for(waits: UserWaits, limit: Duration) {
    let (start, initial) = waits.sample();
    loop {
        let (now, paused) = waits.sample();
        let worked = (now - start).saturating_sub(paused - initial);
        if worked >= limit {
            return;
        }
        tokio::time::sleep(TICK.min(limit - worked)).await;
    }
}

/// What the agent hears when a tool ran out of its time.
pub(super) fn too_long() -> NativeError {
    NativeError::new("page_timeout", "The page did not answer within 30 seconds.")
}
