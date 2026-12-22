//! A flood or a slow reader cannot exhaust the app (spec 123 US4): the host reads a connection
//! only while its frame has fewer than 32 messages and 4 MiB unacknowledged, never reads on
//! after a stall, and bounds connections, messages and the send queue. Every assertion names the
//! counts it saw.

use std::time::Duration;

use serde_json::{json, Value};
use uuid::Uuid;

use super::limits::{MAX_MESSAGE, PER_EXTENSION, PER_HOST, WINDOW_BYTES, WINDOW_MESSAGES};
use super::test_support::{code, setup, Behavior, Server, Setup};
use crate::extensions::bridge::dispatch::{call, CallContext};
use crate::extensions::permissions::WebRequest;

const ACK: &str = "extension_web_socket_ack";
const SEND: &str = "extension_web_socket_send";
const CLOSE: &str = "extension_web_socket_close";
const MESSAGE: &str = "web:socket-message";
/// An address for an entry that never connects.
fn elsewhere() -> WebRequest {
    WebRequest::parse_socket("ws://127.0.0.1:9/").unwrap()
}

const SETTLE: Duration = Duration::from_millis(400);

/// The messages `ctx`'s frame got for `handle` so far.
fn got(s: &Setup, ctx: &CallContext, handle: &str) -> usize {
    s.recorded.of(&ctx.session.frame, MESSAGE, handle).len()
}

/// `(unacknowledged messages, unacknowledged bytes)` the host holds for the connection.
fn open_of(s: &Setup, ctx: &CallContext, handle: &str) -> (Option<u64>, Option<u64>) {
    let found = s
        .host
        .sockets
        .get(ctx.session.extension_id, &ctx.session.frame, handle)
        .expect("the connection is open");
    let frame = &ctx.session.frame;
    (found.flow.open_of(frame), found.flow.open_bytes_of(frame))
}

fn ack(ctx: &CallContext, handle: &str, count: u64) {
    call(ctx, ACK, &json!({ "handle": handle, "count": count })).unwrap();
}

/// Waits until `expected` messages arrived (bounded), then one quiet interval to let more than
/// that show; the count then. A reader that falls short fails the caller's assertion with the
/// count, one that reads too much shows in the count too.
fn settled(s: &Setup, ctx: &CallContext, handle: &str, expected: usize) -> usize {
    s.recorded.wait_until(&format!("{expected} messages"), || {
        got(s, ctx, handle) >= expected
    });
    std::thread::sleep(SETTLE);
    got(s, ctx, handle)
}

#[test]
fn a_flood_is_read_only_as_fast_as_the_frame_acknowledges() {
    let s = setup();
    let server = Server::start(Behavior::Flood {
        count: 500,
        size: 100,
    });
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);

    let first = settled(&s, &s.notes, &handle, WINDOW_MESSAGES as usize);
    assert_eq!(
        (first, open_of(&s, &s.notes, &handle).0),
        (WINDOW_MESSAGES as usize, Some(WINDOW_MESSAGES)),
        "messages that reached the frame and messages open, before any acknowledgement"
    );
    ack(&s.notes, &handle, 10);
    let second = settled(&s, &s.notes, &handle, first + 10);
    assert_eq!(
        (second, open_of(&s, &s.notes, &handle).0),
        (first + 10, Some(WINDOW_MESSAGES)),
        "ten acknowledged, ten more read"
    );
    // A frame that keeps up gets everything.
    s.recorded.wait_until("all 500 messages of the flood", || {
        let open = open_of(&s, &s.notes, &handle).0.unwrap_or(0);
        if open > 0 {
            ack(&s.notes, &handle, open);
        }
        got(&s, &s.notes, &handle) >= 500
    });
    assert_eq!(
        got(&s, &s.notes, &handle),
        500,
        "every message of the flood"
    );
}

#[test]
fn large_messages_stop_the_reading_at_four_mebibytes_before_thirty_two_messages() {
    let s = setup();
    let server = Server::start(Behavior::Flood {
        count: 40,
        size: MAX_MESSAGE,
    });
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);

    let first = settled(&s, &s.notes, &handle, 16);
    let (open, bytes) = open_of(&s, &s.notes, &handle);
    assert_eq!(
        (first, open, bytes),
        (16, Some(16), Some(WINDOW_BYTES)),
        "messages, open messages and open bytes when the reading stopped: 4 MiB is 16 of 256 KiB"
    );
    ack(&s.notes, &handle, 1);
    let after = settled(&s, &s.notes, &handle, 17);
    assert_eq!(
        after,
        17,
        "one acknowledged, one more read (open: {:?})",
        open_of(&s, &s.notes, &handle)
    );
}

#[test]
fn a_frame_that_never_acknowledges_leaves_the_reader_waiting_and_the_close_still_works() {
    let s = setup();
    let server = Server::start(Behavior::Flood {
        count: 200,
        size: 10,
    });
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);

    // The shell would stop waiting after 2 s of silence; a connection never does.
    std::thread::sleep(Duration::from_secs(5));
    let held = got(&s, &s.notes, &handle);
    assert_eq!(
        (held, open_of(&s, &s.notes, &handle).0),
        (32, Some(32)),
        "after 5 s without an acknowledgement the count is held at the window"
    );

    call(&s.notes, CLOSE, &json!({ "handle": handle })).unwrap();
    let ended = server.wait_ended(1, Duration::from_secs(4));
    assert_eq!(
        ended,
        Some(Some(1000)),
        "the server saw the close frame of the extension"
    );
    s.recorded.wait_until("the close event", || {
        !s.recorded
            .of(&s.notes.session.frame, "web:socket-close", &handle)
            .is_empty()
    });
}

#[test]
fn an_acknowledgement_above_what_was_sent_is_cut() {
    let s = setup();
    let server = Server::start(Behavior::Flood {
        count: 100,
        size: 10,
    });
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    let first = settled(&s, &s.notes, &handle, 32);
    assert_eq!(first, 32, "the window");
    ack(&s.notes, &handle, 1_000_000);
    let second = settled(&s, &s.notes, &handle, first + 32);
    assert_eq!(
        (second, open_of(&s, &s.notes, &handle).0),
        (first + 32, Some(32)),
        "a huge acknowledgement frees the window once, never more credit than was sent"
    );
}

#[test]
fn the_ninth_connection_of_an_extension_fails_and_the_open_ones_stay() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    let handles: Vec<String> = (0..PER_EXTENSION)
        .map(|_| s.open(&s.notes, &server))
        .collect();
    let ninth = s.open_with(&s.notes, json!({ "url": server.url() }));
    let error = ninth.unwrap_err();
    assert_eq!(error.code.as_u16(), 7000, "the ninth connection: {error:?}");
    assert_eq!(error.details.unwrap()["reason"], "limit");
    for handle in &handles {
        let sent = call(
            &s.notes,
            SEND,
            &json!({ "handle": handle, "kind": "text", "data": "still open" }),
        );
        assert_eq!(
            code(&sent),
            0,
            "an open connection after the refusal: {sent:?}"
        );
    }
    // Another extension has its own eight.
    s.allow(&s.minimal, server.port);
    s.open(&s.minimal, &server);
}

#[test]
fn the_sixty_fifth_connection_of_the_app_fails() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    // 64 connections of other extensions, still opening: they count.
    let held: Vec<_> = (0..PER_HOST)
        .map(|_| {
            s.host
                .sockets
                .begin(
                    s.host.sockets.epoch(),
                    Uuid::new_v4(),
                    "elsewhere",
                    elsewhere(),
                )
                .expect("within the host limit")
        })
        .collect();
    let refused = s.open_with(&s.notes, json!({ "url": server.url() }));
    assert_eq!(
        code(&refused),
        7000,
        "{} held, the next: {refused:?}",
        held.len()
    );
    drop(held);
    let after = s.open_with(&s.notes, json!({ "url": server.url() }));
    assert_eq!(code(&after), 0, "room again once they are gone: {after:?}");
}

#[test]
fn a_message_of_the_limit_passes_and_one_byte_more_fails_both_ways() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    let exact = "a".repeat(MAX_MESSAGE);
    let over = "a".repeat(MAX_MESSAGE + 1);

    let passed = call(
        &s.notes,
        SEND,
        &json!({ "handle": handle, "kind": "text", "data": exact }),
    );
    assert_eq!(code(&passed), 0, "256 KiB: {passed:?}");
    s.recorded
        .wait_until("the echo of 256 KiB", || got(&s, &s.notes, &handle) == 1);
    let echoed = &s.recorded.of(&s.notes.session.frame, MESSAGE, &handle)[0];
    assert_eq!(
        echoed["data"].as_str().map(str::len),
        Some(MAX_MESSAGE),
        "echoed size"
    );

    let failed = call(
        &s.notes,
        SEND,
        &json!({ "handle": handle, "kind": "text", "data": over }),
    );
    let error = failed.unwrap_err();
    assert_eq!(
        error.code.as_u16(),
        7000,
        "256 KiB + 1 byte sent: {error:?}"
    );
    assert_eq!(error.details.unwrap()["reason"], "limit");
}

#[test]
fn a_received_message_over_the_limit_closes_with_1009_and_tells_the_frame() {
    let s = setup();
    let server = Server::start(Behavior::Flood {
        count: 1,
        size: MAX_MESSAGE + 1,
    });
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    let frame = s.notes.session.frame.clone();
    s.recorded.wait_until("the close event", || {
        !s.recorded
            .of(&frame, "web:socket-close", &handle)
            .is_empty()
    });
    let errors = s.recorded.of(&frame, "web:socket-error", &handle);
    let closes: Vec<Value> = s.recorded.of(&frame, "web:socket-close", &handle);
    assert_eq!(errors.len(), 1, "one error event: {errors:?}");
    assert_eq!(errors[0]["reason"], "limit", "{errors:?}");
    assert_eq!(closes[0]["code"], 1009, "{closes:?}");
    assert_eq!(
        got(&s, &s.notes, &handle),
        0,
        "the message itself never reached the frame"
    );
    let order: Vec<String> = s
        .recorded
        .all_of(&frame)
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(
        order,
        ["web:socket-error", "web:socket-close"],
        "the error comes first"
    );
}

#[test]
fn the_send_queue_is_bounded_and_a_full_one_fails_with_a_limit() {
    let s = setup();
    let server = Server::start(Behavior::Deaf);
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    let chunk = "a".repeat(MAX_MESSAGE);
    let mut accepted = 0;
    let failure = loop {
        let sent = call(
            &s.notes,
            SEND,
            &json!({ "handle": handle, "kind": "text", "data": chunk }),
        );
        match sent {
            Ok(_) => accepted += 1,
            Err(error) => break error,
        }
        assert!(
            accepted < 2_000,
            "{accepted} messages of 256 KiB were queued without a limit"
        );
    };
    assert_eq!(
        (
            failure.code.as_u16(),
            failure.details.clone().map(|d| d["reason"].clone())
        ),
        (7000, Some(json!("limit"))),
        "after {accepted} accepted messages: {failure:?}"
    );
}
