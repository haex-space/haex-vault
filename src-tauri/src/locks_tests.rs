//! Tests for the lock convention of ADR 0033: a poisoned lock is either used again with one
//! warning per call site, or ends the call with [`LockPoisoned`].

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, RwLock};
use std::time::Duration;

use super::{
    lock_or_fail, lock_or_recover, on_failure, read_or_fail, read_or_recover, value_or_recover,
    wait_or_recover, write_or_fail, write_or_recover,
};
use crate::test_log;

fn poisoned_mutex(value: u32) -> Mutex<u32> {
    let mutex = Mutex::new(value);
    let _ = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let _guard = mutex.lock();
                panic!("poisons the mutex on purpose");
            })
            .join()
    });
    assert!(mutex.is_poisoned(), "the mutex should be poisoned");
    mutex
}

fn poisoned_rwlock(value: u32) -> RwLock<u32> {
    let lock = RwLock::new(value);
    let _ = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let _guard = lock.write();
                panic!("poisons the lock on purpose");
            })
            .join()
    });
    assert!(lock.is_poisoned(), "the lock should be poisoned");
    lock
}

/// The warnings that name `line` of this file.
fn warnings_at(line: u32) -> usize {
    let site = format!("{}:{line}:", file!());
    test_log::at_least(log::Level::Warn)
        .lines()
        .filter(|record| record.contains(&site))
        .count()
}

#[test]
fn recovers_a_poisoned_mutex_and_warns_once_per_site() {
    test_log::install();
    let mutex = poisoned_mutex(7);
    let mut line = 0;
    for _ in 0..3 {
        line = line!() + 1;
        let value = *lock_or_recover(&mutex);
        assert_eq!(value, 7, "the recovered guard should hold the value");
    }
    assert_eq!(
        warnings_at(line),
        1,
        "one warning for the call site, not one per call"
    );
}

#[test]
fn recovers_a_poisoned_rwlock_for_reading_and_writing() {
    test_log::install();
    let lock = poisoned_rwlock(3);
    let read_line = line!() + 1;
    let value = *read_or_recover(&lock);
    assert_eq!(value, 3, "the read guard should hold the value");
    let write_line = line!() + 1;
    *write_or_recover(&lock) = 4;
    assert_eq!(
        *read_or_recover(&lock),
        4,
        "the write should have gone through"
    );
    assert_eq!(warnings_at(read_line), 1, "the read site should warn once");
    assert_eq!(
        warnings_at(write_line),
        1,
        "the write site should warn once"
    );
}

#[test]
fn a_healthy_lock_logs_nothing() {
    test_log::install();
    let mutex = Mutex::new(1);
    let line = line!() + 1;
    *lock_or_recover(&mutex) += 1;
    assert_eq!(*lock_or_fail(&mutex).expect("a healthy lock"), 2);
    assert_eq!(warnings_at(line), 0, "a healthy lock should not warn");
}

static FAILURES: AtomicUsize = AtomicUsize::new(0);

#[test]
fn fails_on_a_poisoned_lock_and_tells_the_window() {
    test_log::install();
    on_failure(|| {
        FAILURES.fetch_add(1, Ordering::SeqCst);
    });
    let before = FAILURES.load(Ordering::SeqCst);
    let mutex = poisoned_mutex(1);
    let line = line!() + 1;
    let error = lock_or_fail(&mutex).expect_err("a poisoned lock should fail");
    assert_eq!(
        error.site.file(),
        file!(),
        "the error should name this file"
    );
    assert_eq!(
        error.site.line(),
        line,
        "the error should name the call site"
    );
    let lock = poisoned_rwlock(1);
    assert!(read_or_fail(&lock).is_err(), "a poisoned read should fail");
    assert!(
        write_or_fail(&lock).is_err(),
        "a poisoned write should fail"
    );
    assert_eq!(
        FAILURES.load(Ordering::SeqCst) - before,
        3,
        "each failure tells the window"
    );
    assert_eq!(
        warnings_at(line),
        1,
        "the failure should be logged for its site"
    );
    let haex: crate::HaexError = error.into();
    assert!(
        matches!(haex, crate::HaexError::LockPoisoned),
        "the command error should be LockPoisoned, got {haex:?}"
    );
}

#[test]
fn recovers_a_condvar_wait_on_a_poisoned_mutex_and_warns_once() {
    test_log::install();
    let mutex = poisoned_mutex(5);
    let changed = Condvar::new();
    let guard = lock_or_recover(&mutex);
    let woken = changed.wait_timeout(guard, Duration::from_millis(1));
    let line = line!() + 1;
    let (guard, _) = wait_or_recover(woken);
    assert_eq!(*guard, 5, "the guard after the wait should hold the value");
    assert_eq!(warnings_at(line), 1, "the wait site should warn once");
}

#[test]
fn recovers_the_value_of_a_poisoned_mutex_and_warns_once() {
    test_log::install();
    let mutex = poisoned_mutex(6);
    let line = line!() + 1;
    let value = value_or_recover(mutex.into_inner());
    assert_eq!(value, 6, "the value should be the one the mutex held");
    assert_eq!(warnings_at(line), 1, "the site should warn once");
}
