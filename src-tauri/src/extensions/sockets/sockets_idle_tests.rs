//! An idle connection does not live on (spec 123 FR-022, FR-023, FR-010): a full window that the
//! frame never acknowledges ends it, the host pings and ends a connection that stays silent, and
//! it ends with everything its frames and its extension own. The idle times are shortened for
//! the tests.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde_json::json;

use super::limits::Timing;
use super::test_support::{setup, Behavior, Server, Setup};
use crate::extensions::bridge::dispatch::{call, CallContext};
use crate::extensions::registry::lifecycle::end_running;

const ACK: &str = "extension_web_socket_ack";
const CLOSE_EVENT: &str = "web:socket-close";
const ERROR_EVENT: &str = "web:socket-error";

const NO_ACK: Duration = Duration::from_millis(700);

fn quick(s: &Setup) {
    s.host.sockets.set_timing(Timing {
        no_ack: NO_ACK,
        ping_every: Duration::from_millis(150),
        silent: Duration::from_millis(800),
    });
}

fn events(s: &Setup, ctx: &CallContext, handle: &str, kind: &str) -> Vec<serde_json::Value> {
    s.recorded.of(&ctx.session.frame, kind, handle)
}

fn messages(s: &Setup, ctx: &CallContext, handle: &str) -> usize {
    events(s, ctx, handle, "web:socket-message").len()
}

#[test]
fn a_full_window_without_an_acknowledgement_closes_the_connection() {
    let s = setup();
    quick(&s);
    let server = Server::start(Behavior::Flood {
        count: 50_000,
        size: 10,
    });
    s.allow(&s.notes, server.port);
    let started = Instant::now();
    let handle = s.open(&s.notes, &server);
    s.recorded.wait_until("the close event", || {
        !events(&s, &s.notes, &handle, CLOSE_EVENT).is_empty()
    });
    let took = started.elapsed();
    let close = &events(&s, &s.notes, &handle, CLOSE_EVENT)[0];
    let errors = events(&s, &s.notes, &handle, ERROR_EVENT);
    assert_eq!(
        (close["code"].clone(), close["reason"].clone()),
        (json!(1001), json!("idle")),
        "the close the frame heard: {close}"
    );
    assert_eq!(errors.len(), 1, "one error event before it: {errors:?}");
    assert_eq!(errors[0]["reason"], "timed_out", "{errors:?}");
    assert!(
        took >= NO_ACK && took < NO_ACK * 6,
        "closed {took:?} after open, the window ({} messages) was full the whole time",
        messages(&s, &s.notes, &handle)
    );
    assert!(
        server.wait_ended(1, Duration::from_secs(10)).is_some(),
        "the server saw the connection go"
    );
    assert_eq!(
        s.host.sockets.count_of(s.notes.session.extension_id),
        0,
        "the entry is gone"
    );
}

#[test]
fn acknowledgements_keep_a_full_window_alive() {
    let s = setup();
    quick(&s);
    let server = Server::start(Behavior::Flood {
        count: 50_000,
        size: 10,
    });
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    // One acknowledgement every 300 ms, for more than three times the time that ends an idle
    // connection: each frees one slot, so the window is full again at once.
    let until = Instant::now() + NO_ACK * 4;
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(300));
        call(&s.notes, ACK, &json!({ "handle": handle, "count": 1 })).unwrap();
    }
    let closes = events(&s, &s.notes, &handle, CLOSE_EVENT);
    assert!(
        closes.is_empty(),
        "closed although the frame kept acknowledging: {closes:?} after {} messages",
        messages(&s, &s.notes, &handle)
    );
    assert!(
        messages(&s, &s.notes, &handle) > 32,
        "the acknowledged slots were read on"
    );
}

#[test]
fn a_peer_that_never_answers_a_ping_is_closed() {
    let s = setup();
    quick(&s);
    // Completes the handshake and reads nothing: no pong ever comes.
    let server = Server::start(Behavior::Deaf);
    s.allow(&s.notes, server.port);
    let started = Instant::now();
    let handle = s.open(&s.notes, &server);
    s.recorded.wait_until("the close event", || {
        !events(&s, &s.notes, &handle, CLOSE_EVENT).is_empty()
    });
    let took = started.elapsed();
    let close = &events(&s, &s.notes, &handle, CLOSE_EVENT)[0];
    let errors = events(&s, &s.notes, &handle, ERROR_EVENT);
    assert_eq!(close["code"], 1006, "no answer at all: {close}");
    assert_eq!(
        errors
            .iter()
            .map(|e| e["reason"].clone())
            .collect::<Vec<_>>(),
        [json!("timed_out")],
        "{errors:?}"
    );
    assert!(
        took >= Duration::from_millis(700) && took < Duration::from_secs(10),
        "closed {took:?} after open; the peer was silent for 800 ms"
    );
}

#[test]
fn a_peer_that_answers_pings_stays_open_while_it_has_nothing_to_say() {
    let s = setup();
    quick(&s);
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    // Three times the silence that ends a connection; the pongs are what the host reads.
    std::thread::sleep(Duration::from_millis(2_600));
    let pings = server.seen.pings.load(Ordering::SeqCst);
    assert!(
        events(&s, &s.notes, &handle, CLOSE_EVENT).is_empty(),
        "closed although the peer answered {pings} pings: {:?}",
        s.recorded.all_of(&s.notes.session.frame)
    );
    assert!(
        pings >= 5,
        "pings the server saw in 2.6 s at 150 ms: {pings}"
    );
    let sent = call(
        &s.notes,
        "extension_web_socket_send",
        &json!({ "handle": handle, "kind": "text", "data": "still here" }),
    );
    assert!(
        sent.is_ok(),
        "the connection still takes messages: {sent:?}"
    );
}

#[test]
fn an_unloaded_extension_closes_every_socket_of_all_its_frames() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    let second = s.another_frame(&s.notes);
    let handles = [
        s.open(&s.notes, &server),
        s.open(&s.notes, &server),
        s.open(&second, &server),
    ];
    let extension = s.notes.session.extension_id;
    assert_eq!(s.host.sockets.count_of(extension), 3, "opened: {handles:?}");
    end_running(&s.host, extension);
    assert!(
        server.wait_ended(3, Duration::from_millis(2_500)).is_some(),
        "the server saw {} of 3 connections end",
        server.ended()
    );
    assert_eq!(
        s.host.sockets.count_of(extension),
        0,
        "no entry of the unloaded extension is left"
    );
    for (ctx, handle) in [
        (&s.notes, &handles[0]),
        (&s.notes, &handles[1]),
        (&second, &handles[2]),
    ] {
        assert!(
            s.host
                .sockets
                .get(extension, &ctx.session.frame, handle)
                .is_none(),
            "{handle} of {} still answers",
            ctx.session.frame
        );
    }
}
