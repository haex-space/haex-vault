//! The time the host core works with (research R2). Issued-at and expiry are wall-clock times
//! compared between two devices, so the clock is a function a test can move.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since the Unix epoch, in the same shape as `chat::peer::delivery::Clock`.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// The system time as a [`Clock`].
pub fn system_clock() -> Clock {
    Arc::new(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
            .unwrap_or(0)
    })
}
