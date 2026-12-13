//! Shared synchronization for tests that write self-test rows while the local-data barrier is held.

use tokio::sync::{Mutex, MutexGuard};

static TURN: Mutex<()> = Mutex::const_new(());

/// Takes the turn from a plain test.
pub(crate) fn turn() -> MutexGuard<'static, ()> {
    TURN.blocking_lock()
}

/// Takes the turn from an async test, which may hold it across an await.
pub(crate) async fn turn_async() -> MutexGuard<'static, ()> {
    TURN.lock().await
}
