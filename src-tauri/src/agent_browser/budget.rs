//! How long one browser tool may work (spec 065 FR-030): 30 s, the time it waits for the user not
//! counted. A page whose script never gives way, or that never answers, ends the call this way.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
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
pub(super) struct UserWaits(Arc<AtomicUsize>);

/// One such wait; it ends when this is dropped, also with a cancelled future.
pub(super) struct UserWait(Arc<AtomicUsize>);

impl UserWaits {
    pub(super) fn begin(&self) -> UserWait {
        self.0.fetch_add(1, Ordering::SeqCst);
        UserWait(Arc::clone(&self.0))
    }

    pub(super) fn any(&self) -> bool {
        self.0.load(Ordering::SeqCst) > 0
    }
}

impl Drop for UserWait {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Ends once the call has worked for `limit` outside of `waits`.
pub(super) async fn worked_for(waits: UserWaits, limit: Duration) {
    let mut worked = Duration::ZERO;
    while worked < limit {
        let before = Instant::now();
        tokio::time::sleep(TICK.min(limit - worked)).await;
        if !waits.any() {
            worked += before.elapsed();
        }
    }
}

/// What the agent hears when a tool ran out of its time.
pub(super) fn too_long() -> NativeError {
    NativeError::new("page_timeout", "The page did not answer within 30 seconds.")
}
