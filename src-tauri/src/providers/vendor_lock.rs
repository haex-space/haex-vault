//! One lifecycle lock per delegate vendor (spec 121 FR-010).
//!
//! A sign-in persists a connection in two writes (the marker of the provider row and, for Abacus AI,
//! the entry of the password manager); a sign-out clears the same two. Run side by side the two can
//! interleave so that the row reads "signed out" while the entry is stored, or the other way
//! round. Whoever writes or clears a vendor's connection holds this lock for the whole of it, so
//! one finishes before the other starts. It is per vendor: another vendor's sign-in never waits.
//! A vault session is one process (spec 013), so a process-wide table needs no vault key.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

static LOCKS: LazyLock<Mutex<HashMap<String, Arc<AsyncMutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Waits for the lifecycle of `vendor` and holds it until the guard drops.
pub(crate) async fn hold(vendor: &str) -> OwnedMutexGuard<()> {
    let lock = LOCKS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(vendor.to_owned())
        .or_default()
        .clone();
    lock.lock_owned().await
}
