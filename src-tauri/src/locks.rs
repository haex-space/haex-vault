//! The one way to take a `std::sync` lock (ADR 0033).
//!
//! A lock is poisoned when a thread panicked while holding it. Most locks guard state a later
//! call can use as it is: [`lock_or_recover`] (and [`read_or_recover`], [`write_or_recover`])
//! takes the lock anyway and writes one warning per call site and process to the diagnostic log;
//! [`wait_or_recover`] does the same for the guard a `Condvar` wait hands back, and
//! [`value_or_recover`] for any other `LockResult` (`Mutex::into_inner`, a poisoned `try_write`).
//! A lock whose half-changed state could corrupt the vault uses [`lock_or_fail`] (and
//! [`read_or_fail`], [`write_or_fail`]): the call ends with [`LockPoisoned`], which becomes
//! [`crate::HaexError::LockPoisoned`], and the window shows "Interner Fehler – bitte die App neu
//! starten". ADR 0033 lists the locks of that kind.
//!
//! The call site is the caller's source location (`#[track_caller]`), so no call site names
//! itself and two never share a name.

use std::collections::HashSet;
use std::panic::Location;
use std::sync::{
    LockResult, Mutex, MutexGuard, OnceLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard,
};

/// The event of a failed [`lock_or_fail`]; the window shows the restart toast.
pub const EVENT_FAILED: &str = "haex:internal-error";

/// A lock of [`ADR 0033`'s list](self) was poisoned; the call did nothing more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("internal error: the lock at {site} was poisoned")]
pub struct LockPoisoned {
    /// Where the lock was taken.
    pub site: &'static Location<'static>,
}

/// Call sites that already logged their poisoned lock in this process.
static LOGGED: Mutex<Option<HashSet<&'static Location<'static>>>> = Mutex::new(None);
/// Told of every failed [`lock_or_fail`]; the app announces it to the window.
static ON_FAILURE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Sets what a failed [`lock_or_fail`] tells the window; the first call wins.
pub fn on_failure(notify: impl Fn() + Send + Sync + 'static) {
    let _ = ON_FAILURE.set(Box::new(notify));
}

/// Takes `mutex`; a poisoned one is used anyway and logged once for this call site.
#[track_caller]
pub fn lock_or_recover<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    let site = Location::caller();
    mutex.lock().unwrap_or_else(|poison| recover(poison, site))
}

/// Reads `lock`; a poisoned one is used anyway and logged once for this call site.
#[track_caller]
pub fn read_or_recover<T: ?Sized>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    let site = Location::caller();
    lock.read().unwrap_or_else(|poison| recover(poison, site))
}

/// Writes `lock`; a poisoned one is used anyway and logged once for this call site.
#[track_caller]
pub fn write_or_recover<T: ?Sized>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    let site = Location::caller();
    lock.write().unwrap_or_else(|poison| recover(poison, site))
}

/// The guard a `Condvar` wait hands back (`wait(..)`, `wait_timeout(..)`, ...); one taken back
/// from a poisoned mutex is used anyway and logged once for this call site.
#[track_caller]
pub fn wait_or_recover<G>(woken: LockResult<G>) -> G {
    let site = Location::caller();
    woken.unwrap_or_else(|poison| recover(poison, site))
}

/// The value of any other `LockResult` (`Mutex::into_inner`, the guard of a poisoned
/// `try_lock`/`try_write`); a poisoned one is used anyway and logged once for this call site.
#[track_caller]
pub fn value_or_recover<T>(result: LockResult<T>) -> T {
    let site = Location::caller();
    result.unwrap_or_else(|poison| recover(poison, site))
}

/// Takes `mutex`, or [`LockPoisoned`] when it is poisoned (a lock of ADR 0033's list).
#[track_caller]
pub fn lock_or_fail<T: ?Sized>(mutex: &Mutex<T>) -> Result<MutexGuard<'_, T>, LockPoisoned> {
    let site = Location::caller();
    mutex.lock().map_err(|_| fail(site))
}

/// Reads `lock`, or [`LockPoisoned`] when it is poisoned (a lock of ADR 0033's list).
#[track_caller]
pub fn read_or_fail<T: ?Sized>(lock: &RwLock<T>) -> Result<RwLockReadGuard<'_, T>, LockPoisoned> {
    let site = Location::caller();
    lock.read().map_err(|_| fail(site))
}

/// Writes `lock`, or [`LockPoisoned`] when it is poisoned (a lock of ADR 0033's list).
#[track_caller]
pub fn write_or_fail<T: ?Sized>(lock: &RwLock<T>) -> Result<RwLockWriteGuard<'_, T>, LockPoisoned> {
    let site = Location::caller();
    lock.write().map_err(|_| fail(site))
}

// The one place that takes a poisoned lock's value (ADR 0033).
#[allow(clippy::disallowed_methods)]
fn recover<G>(poison: PoisonError<G>, site: &'static Location<'static>) -> G {
    if first_time(site) {
        log::warn!("a poisoned lock was taken again and its state used as it is: {site}");
    }
    poison.into_inner()
}

fn fail(site: &'static Location<'static>) -> LockPoisoned {
    if first_time(site) {
        log::error!("a poisoned lock ended the call, the app must restart: {site}");
    }
    if let Some(notify) = ON_FAILURE.get() {
        notify();
    }
    LockPoisoned { site }
}

/// `true` the first time `site` asks in this process.
// `LOGGED` is never held across code that can panic, so its own poison holds a whole set.
#[allow(clippy::disallowed_methods)]
fn first_time(site: &'static Location<'static>) -> bool {
    LOGGED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashSet::new)
        .insert(site)
}

#[cfg(test)]
#[path = "locks_tests.rs"]
mod tests;
