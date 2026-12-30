use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use super::*;

#[test]
fn an_answer_is_returned() {
    let (tx, rx) = mpsc::channel();
    tx.send(7).expect("send");
    assert_eq!(recv_answer(&rx, Duration::from_secs(5)), Some(7));
}

#[test]
fn no_answer_within_the_limit_is_none() {
    let (_tx, rx) = mpsc::channel::<u8>();
    let began = Instant::now();
    assert_eq!(recv_answer(&rx, Duration::from_millis(80)), None);
    assert!(began.elapsed() >= Duration::from_millis(70));
}

#[test]
fn a_gone_sender_is_none_at_once() {
    let (tx, rx) = mpsc::channel::<u8>();
    drop(tx);
    let began = Instant::now();
    assert_eq!(recv_answer(&rx, Duration::from_secs(5)), None);
    assert!(began.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_cancel_in_the_scope_ends_the_wait_at_once() {
    let (_tx, rx) = mpsc::channel::<u8>();
    let cancel = Arc::new(AtomicBool::new(false));
    let scope = WaitScope::new(Arc::clone(&cancel));
    let _guard = scope.enter();
    let canceller = {
        let cancel = Arc::clone(&cancel);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(60));
            cancel.store(true, Ordering::Release);
        })
    };
    let began = Instant::now();
    assert_eq!(recv_answer(&rx, Duration::from_secs(30)), None);
    assert!(began.elapsed() < Duration::from_secs(1));
    canceller.join().expect("canceller");
}

#[test]
fn a_wait_in_a_scope_is_recorded_and_outside_one_it_is_not() {
    user_wait(|| thread::sleep(Duration::from_millis(5)));
    let scope = WaitScope::new(Arc::new(AtomicBool::new(false)));
    {
        let _guard = scope.enter();
        user_wait(|| thread::sleep(Duration::from_millis(40)));
    }
    assert!(scope.take_recorded() >= Duration::from_millis(35));
    assert_eq!(scope.take_recorded(), Duration::ZERO, "taken once");
    assert!(scope.waiting_since().is_none());
}

#[test]
fn a_wait_inside_a_wait_counts_once() {
    let scope = WaitScope::new(Arc::new(AtomicBool::new(false)));
    let _guard = scope.enter();
    let began = Instant::now();
    user_wait(|| {
        user_wait(|| thread::sleep(Duration::from_millis(50)));
        assert!(scope.waiting_since().is_some(), "still waiting");
    });
    assert!(scope.take_recorded() <= began.elapsed());
}
