use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::*;

fn bounds() -> QueueBounds {
    QueueBounds {
        running_device: 2,
        running_per_extension: 1,
        waiting_device: 3,
        waiting_per_extension: 1,
    }
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

fn no_cancel() -> AtomicBool {
    AtomicBool::new(false)
}

fn waiting(scheduler: &Scheduler) -> usize {
    scheduler.state().waiting.len()
}

fn wait_until(condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(10), "waited too long");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_call_runs_at_once_when_there_is_room() {
    let scheduler = Scheduler::new(bounds());
    let start = Instant::now();
    let _slot = scheduler
        .acquire(Uuid::new_v4(), soon(), &no_cancel())
        .expect("a slot");
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(scheduler.accepted(), 1);
}

#[test]
fn a_second_call_of_the_same_extension_waits_and_runs_when_the_first_ends() {
    let scheduler = Scheduler::new(bounds());
    let extension = Uuid::new_v4();
    let first = scheduler
        .acquire(extension, soon(), &no_cancel())
        .expect("first");
    std::thread::scope(|scope| {
        let second = scope.spawn(|| {
            scheduler
                .acquire(extension, soon(), &no_cancel())
                .map(|_| ())
        });
        wait_until(|| waiting(&scheduler) == 1);
        assert!(!second.is_finished(), "it waits while the first runs");
        drop(first);
        assert_eq!(second.join().expect("thread"), Ok(()));
    });
    assert_eq!(scheduler.accepted(), 2);
}

#[test]
fn a_third_call_of_an_extension_with_one_waiting_fails_at_once() {
    let scheduler = Scheduler::new(bounds());
    let extension = Uuid::new_v4();
    let _first = scheduler
        .acquire(extension, soon(), &no_cancel())
        .expect("first");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            scheduler
                .acquire(extension, soon(), &no_cancel())
                .map(|_| ())
        });
        wait_until(|| waiting(&scheduler) == 1);
        let start = Instant::now();
        let third = scheduler.acquire(extension, soon(), &no_cancel());
        assert_eq!(third.err(), Some(InvocationError::Busy));
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "no waiting for a full place"
        );
        drop(_first);
    });
}

#[test]
fn the_waiting_places_of_the_device_are_bounded() {
    let scheduler = Scheduler::new(QueueBounds {
        running_device: 1,
        running_per_extension: 1,
        waiting_device: 2,
        waiting_per_extension: 2,
    });
    let hold = scheduler
        .acquire(Uuid::new_v4(), soon(), &no_cancel())
        .expect("running");
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                scheduler
                    .acquire(Uuid::new_v4(), soon(), &no_cancel())
                    .map(|_| ())
            });
        }
        wait_until(|| waiting(&scheduler) == 2);
        let overflow = scheduler.acquire(Uuid::new_v4(), soon(), &no_cancel());
        assert_eq!(overflow.err(), Some(InvocationError::Busy));
        drop(hold);
    });
}

#[test]
fn waiters_of_two_extensions_are_served_round_robin() {
    let scheduler = Scheduler::new(QueueBounds {
        running_device: 1,
        running_per_extension: 1,
        waiting_device: 8,
        waiting_per_extension: 4,
    });
    let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
    let hold = scheduler.acquire(a, soon(), &no_cancel()).expect("a runs");
    let (served, order) = mpsc::channel::<&'static str>();
    std::thread::scope(|scope| {
        // Arrival order: a1, a2, b1; round robin serves a1, b1, a2.
        for (name, extension) in [("a1", a), ("a2", a), ("b1", b)] {
            let served = served.clone();
            let scheduler = &scheduler;
            scope.spawn(move || {
                let slot = scheduler
                    .acquire(extension, soon(), &no_cancel())
                    .expect("served");
                served.send(name).expect("send");
                std::thread::sleep(Duration::from_millis(20));
                drop(slot);
            });
            let before = waiting(&scheduler);
            wait_until(|| waiting(&scheduler) > before);
        }
        drop(hold);
        let got: Vec<&str> = (0..3).map(|_| order.recv().expect("served")).collect();
        assert_eq!(got, ["a1", "b1", "a2"]);
    });
}

#[test]
fn a_waiter_whose_deadline_passes_leaves_the_queue_with_busy_and_frees_its_place() {
    let scheduler = Scheduler::new(QueueBounds {
        running_device: 1,
        running_per_extension: 1,
        waiting_device: 1,
        waiting_per_extension: 1,
    });
    let _hold = scheduler
        .acquire(Uuid::new_v4(), soon(), &no_cancel())
        .expect("running");
    let waiter = Uuid::new_v4();
    let start = Instant::now();
    let outcome = scheduler.acquire(
        waiter,
        Instant::now() + Duration::from_millis(100),
        &no_cancel(),
    );
    assert_eq!(outcome.err(), Some(InvocationError::Busy));
    assert!(start.elapsed() >= Duration::from_millis(100));
    assert_eq!(waiting(&scheduler), 0, "the place is free again");
    // The place can be used by the next waiter.
    let again = scheduler.acquire(
        waiter,
        Instant::now() + Duration::from_millis(20),
        &no_cancel(),
    );
    assert_eq!(again.err(), Some(InvocationError::Busy));
}

#[test]
fn a_cancel_ends_the_wait_with_cancelled() {
    let scheduler = Scheduler::new(bounds());
    let extension = Uuid::new_v4();
    let _hold = scheduler
        .acquire(extension, soon(), &no_cancel())
        .expect("running");
    let cancel = Arc::new(AtomicBool::new(false));
    std::thread::scope(|scope| {
        let waiter = scope.spawn(|| scheduler.acquire(extension, soon(), &cancel).map(|_| ()));
        wait_until(|| waiting(&scheduler) == 1);
        cancel.store(true, std::sync::atomic::Ordering::Release);
        assert_eq!(
            waiter.join().expect("thread"),
            Err(InvocationError::Cancelled)
        );
    });
    assert_eq!(waiting(&scheduler), 0);
}

#[test]
fn a_burst_ends_every_call_with_a_place_or_busy_and_loses_none() {
    let scheduler = Scheduler::new(bounds());
    let extensions: Vec<Uuid> = (0..3).map(|_| Uuid::new_v4()).collect();
    let results: Vec<Result<(), InvocationError>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..40)
            .map(|n| {
                let scheduler = &scheduler;
                let extension = extensions[n % 3];
                scope.spawn(move || {
                    scheduler
                        .acquire(
                            extension,
                            Instant::now() + Duration::from_secs(5),
                            &AtomicBool::new(false),
                        )
                        .map(|slot| {
                            std::thread::sleep(Duration::from_millis(5));
                            drop(slot);
                        })
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("thread"))
            .collect()
    });
    assert_eq!(results.len(), 40);
    let served = results.iter().filter(|r| r.is_ok()).count();
    let busy = results
        .iter()
        .filter(|r| **r == Err(InvocationError::Busy))
        .count();
    assert_eq!(
        served + busy,
        40,
        "every call ended with a place or Busy: {results:?}"
    );
    assert_eq!(scheduler.accepted(), served);
    assert!(served >= 3, "the bounds let calls through");
    assert_eq!(waiting(&scheduler), 0);
}
