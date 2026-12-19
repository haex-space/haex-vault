use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;

fn frames(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn send(flow: &Flow, frame: &str, count: u64) {
    for _ in 0..count {
        flow.sent(frame);
    }
}

/// Whether `wait_for_room` returns within a short time.
fn has_room(flow: &Arc<Flow>, open: &[&str]) -> bool {
    let (flow, open) = (Arc::clone(flow), frames(open));
    let waiter = std::thread::spawn(move || flow.wait_for_room(|| open.clone()));
    let until = Instant::now() + Duration::from_millis(100);
    while !waiter.is_finished() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    waiter.is_finished()
}

#[test]
fn a_frame_that_never_acknowledged_is_not_waited_for() {
    let flow = Arc::new(Flow::default());
    send(&flow, "old-sdk", WINDOW * 4);
    assert!(has_room(&flow, &["old-sdk"]));
}

#[test]
fn an_acknowledging_frame_holds_the_reading_at_the_window() {
    let flow = Arc::new(Flow::default());
    send(&flow, "f", 1);
    flow.acknowledge("f", 1);
    send(&flow, "f", WINDOW - 1);
    assert!(has_room(&flow, &["f"]));
    send(&flow, "f", 1);
    assert!(!has_room(&flow, &["f"]), "a full window waits");
    flow.acknowledge("f", 1);
    assert!(has_room(&flow, &["f"]));
}

#[test]
fn a_waiting_reader_goes_on_when_acknowledged_closed_or_ended() {
    let full = || {
        let flow = Arc::new(Flow::default());
        flow.acknowledge("f", 0);
        send(&flow, "f", WINDOW);
        flow
    };
    let released = |flow: &Arc<Flow>, open: &'static [&'static str], release: &dyn Fn(&Flow)| {
        let waiting = Arc::clone(flow);
        let waiter = std::thread::spawn(move || waiting.wait_for_room(|| frames(open)));
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiter.is_finished());
        release(flow);
        waiter.join().unwrap();
    };
    released(&full(), &["f"], &|flow| flow.acknowledge("f", 5));
    released(&full(), &["f"], &|flow| flow.end());
    // The frame closed: the next look (after `RECHECK`) no longer finds it.
    let flow = full();
    let closed = Arc::new(Mutex::new(false));
    let open = {
        let closed = Arc::clone(&closed);
        move || {
            if *closed.lock().unwrap() {
                Vec::new()
            } else {
                frames(&["f"])
            }
        }
    };
    let waiting = Arc::clone(&flow);
    let waiter = std::thread::spawn(move || waiting.wait_for_room(open));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!waiter.is_finished());
    *closed.lock().unwrap() = true;
    waiter.join().unwrap();
}

#[test]
fn the_slowest_acknowledging_frame_sets_the_pace() {
    let flow = Arc::new(Flow::default());
    for frame in ["fast", "slow"] {
        flow.acknowledge(frame, 0);
        send(&flow, frame, WINDOW);
    }
    flow.acknowledge("fast", WINDOW);
    assert!(!has_room(&flow, &["fast", "slow"]));
    flow.acknowledge("slow", 1);
    assert!(has_room(&flow, &["fast", "slow"]));
}

#[test]
fn a_frame_cannot_acknowledge_more_than_it_was_sent() {
    let flow = Arc::new(Flow::default());
    // The first acknowledgement only starts the counting.
    flow.acknowledge("f", 1_000);
    send(&flow, "f", WINDOW);
    assert!(!has_room(&flow, &["f"]));
    flow.acknowledge("f", 1_000);
    assert_eq!(flow.open_of("f"), Some(0));
    send(&flow, "f", WINDOW);
    assert!(
        !has_room(&flow, &["f"]),
        "a count beyond the sent is cut off"
    );
}

#[test]
fn a_frame_that_stops_acknowledging_is_waited_for_only_until_the_stall() {
    let stall = Duration::from_millis(400);
    let flow = Arc::new(Flow::with_stall(stall));
    for frame in ["live", "stuck"] {
        flow.acknowledge(frame, 0);
        send(&flow, frame, WINDOW);
    }
    flow.acknowledge("live", WINDOW);
    assert!(
        !has_room(&flow, &["live", "stuck"]),
        "full, not yet stalled"
    );
    let waiting = Arc::clone(&flow);
    let started = Instant::now();
    std::thread::spawn(move || waiting.wait_for_room(|| frames(&["live", "stuck"])))
        .join()
        .unwrap();
    assert!(started.elapsed() + Duration::from_millis(100) >= stall);
    assert_eq!(flow.open_of("stuck"), None, "no longer waited for");
    assert_eq!(
        flow.open_of("live"),
        Some(0),
        "the other frame still counts"
    );

    // Acknowledging again, the frame counts again, from zero.
    flow.acknowledge("stuck", 7);
    assert_eq!(flow.open_of("stuck"), Some(0));
    send(&flow, "stuck", WINDOW);
    assert!(!has_room(&flow, &["live", "stuck"]));
    flow.acknowledge("stuck", 1);
    assert!(has_room(&flow, &["live", "stuck"]));
}

#[test]
fn a_frame_whose_page_loaded_anew_is_not_waited_for_until_it_acknowledges() {
    let flow = Arc::new(Flow::default());
    flow.acknowledge("f", 0);
    send(&flow, "f", WINDOW);
    assert!(!has_room(&flow, &["f"]));
    flow.forget("f");
    assert!(has_room(&flow, &["f"]));
    send(&flow, "f", WINDOW * 2);
    assert!(
        has_room(&flow, &["f"]),
        "the new page has not acknowledged yet"
    );
    flow.acknowledge("f", 1);
    send(&flow, "f", WINDOW);
    assert!(!has_room(&flow, &["f"]));
}

/// A connection's flow: 32 messages or 4 MiB, never bypassed.
fn connection_flow() -> Arc<Flow> {
    Arc::new(Flow::with_window(WINDOW, 4 * 1024 * 1024).strict())
}

/// Whether `wait_for_room_async` for an event of `bytes` bytes returns within a short time.
async fn has_room_async(flow: &Arc<Flow>, bytes: u64) -> bool {
    tokio::time::timeout(
        Duration::from_millis(100),
        flow.wait_for_room_async(|| frames(&["f"]), bytes),
    )
    .await
    .is_ok()
}

#[tokio::test]
async fn the_byte_window_blocks_before_the_message_window_when_each_message_is_large() {
    let flow = connection_flow();
    let large = 256 * 1024;
    let mut sent = 0;
    while has_room_async(&flow, 0).await {
        flow.sent_sized("f", large);
        sent += 1;
        assert!(sent <= WINDOW, "the message window must hold too");
    }
    assert_eq!(
        (sent, flow.open_of("f"), flow.open_bytes_of("f")),
        (16, Some(16), Some(4 * 1024 * 1024)),
        "messages sent, open and open bytes when the reading stopped"
    );
    flow.acknowledge("f", 1);
    assert_eq!(flow.open_bytes_of("f"), Some(15 * large));
    assert!(
        has_room_async(&flow, large).await,
        "one acknowledged, one fits"
    );
}

#[tokio::test]
async fn a_message_that_would_pass_the_byte_window_waits_after_it_was_read() {
    let flow = connection_flow();
    flow.sent_sized("f", 3 * 1024 * 1024);
    assert!(has_room_async(&flow, 0).await, "room before the next read");
    assert!(
        !has_room_async(&flow, 1024 * 1024 + 1).await,
        "3 MiB open and 1 MiB + 1 more would pass 4 MiB"
    );
    assert!(
        has_room_async(&flow, 1024 * 1024).await,
        "exactly 4 MiB fits"
    );
}

#[tokio::test]
async fn the_message_window_blocks_small_messages() {
    let flow = connection_flow();
    for _ in 0..WINDOW {
        flow.sent_sized("f", 10);
    }
    assert!(!has_room_async(&flow, 0).await, "32 open messages wait");
    flow.acknowledge("f", 1);
    assert!(has_room_async(&flow, 10).await);
    assert_eq!(
        flow.open_bytes_of("f"),
        Some(310),
        "the acknowledged size is released"
    );
}

#[tokio::test]
async fn a_strict_flow_waits_for_a_frame_that_never_acknowledged_and_never_stalls() {
    let flow = Arc::new(Flow::with_window(WINDOW, 4 * 1024 * 1024).strict());
    for _ in 0..WINDOW {
        flow.sent_sized("f", 1);
    }
    // The shell would stop waiting for this frame at once (it never acknowledged) or after the
    // stall; a connection never does.
    assert!(
        !has_room_async(&flow, 0).await,
        "full from the first window"
    );
    tokio::time::sleep(STALL + Duration::from_millis(500)).await;
    assert!(
        !has_room_async(&flow, 0).await,
        "still waiting after the stall time of {STALL:?}, open: {:?}",
        flow.open_of("f")
    );
    assert_eq!(
        flow.open_of("f"),
        Some(WINDOW),
        "the count is held at the window"
    );
}

#[tokio::test]
async fn the_async_wait_goes_on_when_acknowledged_closed_or_ended() {
    let full = || {
        let flow = connection_flow();
        for _ in 0..WINDOW {
            flow.sent_sized("f", 1);
        }
        flow
    };
    let waits = |flow: &Arc<Flow>, open: Arc<Mutex<Vec<String>>>| {
        let flow = Arc::clone(flow);
        tokio::spawn(async move {
            flow.wait_for_room_async(|| open.lock().unwrap().clone(), 0)
                .await;
        })
    };
    let frames_f = || Arc::new(Mutex::new(frames(&["f"])));

    let flow = full();
    let waiter = waits(&flow, frames_f());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!waiter.is_finished());
    flow.acknowledge("f", 1);
    tokio::time::timeout(Duration::from_secs(2), waiter)
        .await
        .expect("acknowledged")
        .unwrap();

    let flow = full();
    let waiter = waits(&flow, frames_f());
    tokio::time::sleep(Duration::from_millis(50)).await;
    flow.end();
    tokio::time::timeout(Duration::from_secs(2), waiter)
        .await
        .expect("ended")
        .unwrap();

    let flow = full();
    let open = frames_f();
    let waiter = waits(&flow, Arc::clone(&open));
    tokio::time::sleep(Duration::from_millis(50)).await;
    open.lock().unwrap().clear();
    tokio::time::timeout(Duration::from_secs(2), waiter)
        .await
        .expect("the frame closed")
        .unwrap();
}

#[tokio::test]
async fn the_async_wait_of_the_shells_flow_stops_at_the_stall_like_the_blocking_one() {
    let flow = Arc::new(Flow::with_stall(Duration::from_millis(300)));
    flow.acknowledge("f", 0);
    send(&flow, "f", WINDOW);
    let started = Instant::now();
    tokio::time::timeout(
        Duration::from_secs(3),
        flow.wait_for_room_async(|| frames(&["f"]), 0),
    )
    .await
    .expect("a stalled frame is no longer waited for");
    assert!(started.elapsed() >= Duration::from_millis(250));
    assert_eq!(flow.open_of("f"), None, "no longer waited for");
}

#[test]
fn every_acknowledgement_is_counted_whatever_it_acknowledges() {
    let flow = Flow::default();
    assert_eq!(flow.acknowledgements(), 0);
    flow.acknowledge("f", 1);
    flow.acknowledge("f", 1_000_000);
    flow.acknowledge("other", 3);
    assert_eq!(
        flow.acknowledgements(),
        3,
        "a reader that waits for room tells from two readings that one came meanwhile"
    );
}
