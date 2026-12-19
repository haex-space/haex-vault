//! How a connection ends and what the frame is told (spec 123 FR-004, FR-006, FR-010): protocol
//! errors, the code of a close, a writer that fails, a writer stuck in a send, and the sweep for
//! withdrawn grants when the grants cannot be read. Every message names what the test saw.

use std::time::{Duration, Instant};

use serde_json::json;
use uuid::Uuid;

use super::limits::MAX_MESSAGE;
use super::registry::Refused;
use super::test_support::{grants_for, setup, Behavior, Server, Setup};
use crate::extensions::bridge::dispatch::{call, CallContext};
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use crate::extensions::permissions::WebRequest;

const SEND: &str = "extension_web_socket_send";
const CLOSE: &str = "extension_web_socket_close";
const CLOSE_EVENT: &str = "web:socket-close";

fn closes(s: &Setup, ctx: &CallContext, handle: &str) -> Vec<serde_json::Value> {
    s.recorded.of(&ctx.session.frame, CLOSE_EVENT, handle)
}

fn wait_for_close(s: &Setup, ctx: &CallContext, handle: &str) -> serde_json::Value {
    s.recorded
        .wait_until("the close event", || !closes(s, ctx, handle).is_empty());
    closes(s, ctx, handle)[0].clone()
}

/// Queues 256 KiB messages until the queue is full: the writer is then stuck in a send.
fn fill_the_queue(s: &Setup, handle: &str) {
    let chunk = "a".repeat(MAX_MESSAGE);
    for round in 0..2_000 {
        let sent = call(
            &s.notes,
            SEND,
            &json!({ "handle": handle, "kind": "text", "data": chunk }),
        );
        if sent.is_err() {
            return;
        }
        assert!(round < 1_999, "no limit after {round} messages");
    }
}

#[test]
fn a_protocol_error_after_the_upgrade_is_an_error_event_and_then_the_close() {
    let s = setup();
    let server = Server::start(Behavior::Garbage);
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    let close = wait_for_close(&s, &s.notes, &handle);
    let order: Vec<(String, serde_json::Value)> = s.recorded.all_of(&s.notes.session.frame);
    let kinds: Vec<&str> = order.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["web:socket-error", "web:socket-close"],
        "events in order: {order:?}"
    );
    assert_eq!(order[0].1["reason"], "handshake_failed", "{order:?}");
    assert_eq!(
        close["code"], 1006,
        "the close after a protocol error: {close}"
    );
}

#[test]
fn the_close_event_carries_what_the_peer_answered_and_1006_when_it_did_not() {
    let s = setup();
    let echo = Server::start(Behavior::Echo);
    let deaf = Server::start(Behavior::Deaf);
    for server in [&echo, &deaf] {
        s.allow(&s.notes, server.port);
    }
    let (answering, silent) = (s.open(&s.notes, &echo), s.open(&s.notes, &deaf));
    let close = |handle: &str, code: u16| {
        call(&s.notes, CLOSE, &json!({ "handle": handle, "code": code })).unwrap();
    };
    close(&answering, 4000);
    close(&silent, 1000);
    let answered = wait_for_close(&s, &s.notes, &answering);
    assert_eq!(
        answered["code"], 4000,
        "the peer answered with the code it saw: {answered}"
    );
    let unanswered = wait_for_close(&s, &s.notes, &silent);
    assert_eq!(
        unanswered["code"], 1006,
        "no close frame came back, so not the 1000 the extension asked for: {unanswered}"
    );
}

#[test]
fn a_writer_that_fails_ends_the_connection_for_a_reader_that_waits_for_room() {
    let s = setup();
    // 100 messages are more than the window: the reader stops at 32 and never sees the end.
    let server = Server::start(Behavior::FloodThenDrop(100));
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    assert!(
        server.wait_ended(1, Duration::from_secs(10)).is_some(),
        "the server dropped the connection"
    );
    let ctx = &s.notes;
    s.recorded
        .wait_until("the close event after failing writes", || {
            let _ = call(
                ctx,
                SEND,
                &json!({ "handle": handle, "kind": "text", "data": "into the void" }),
            );
            !closes(&s, ctx, &handle).is_empty()
        });
    let close = &closes(&s, ctx, &handle)[0];
    assert_eq!(close["code"], 1006, "{close}");
    s.recorded.wait_until("the handle is gone", || {
        s.host
            .sockets
            .get(ctx.session.extension_id, &ctx.session.frame, &handle)
            .is_none()
    });
}

#[test]
fn a_finished_reader_releases_a_writer_that_is_stuck_in_a_send() {
    let s = setup();
    let server = Server::start(Behavior::LateCloseAndDeaf(Duration::from_secs(2)));
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    let ctx = &s.notes;
    let shared = s
        .host
        .sockets
        .get(ctx.session.extension_id, &ctx.session.frame, &handle)
        .expect("open")
        .shared;
    fill_the_queue(&s, &handle);
    let close = wait_for_close(&s, ctx, &handle);
    let heard = Instant::now();
    assert_eq!(
        close["code"], 1000,
        "the close frame the server sent: {close}"
    );
    s.recorded
        .wait_until("the writer lets go", || shared.writer_done.is_cancelled());
    assert!(
        heard.elapsed() < Duration::from_secs(5),
        "the writer was stuck for {:?} after the reader finished",
        heard.elapsed()
    );
}

fn entry(s: &Setup, extension: Uuid, frame: &str) -> super::registry::Opening {
    let request = WebRequest::parse_socket("ws://127.0.0.1:9/").unwrap();
    let sockets = &s.host.sockets;
    match sockets.begin(sockets.epoch(), extension, frame, request) {
        Ok(opening) => opening,
        Err(Refused::Limit) => panic!("no room for a connection"),
        Err(Refused::Ended) => panic!("nothing ended yet"),
    }
}

#[test]
fn grants_that_cannot_be_read_end_the_connections_of_that_extension_only() {
    let s = setup();
    let (unreadable, readable) = (Uuid::new_v4(), Uuid::new_v4());
    let (first, second) = (entry(&s, unreadable, "a"), entry(&s, readable, "b"));
    let device = s.notes.device;
    s.host.sockets.end_revoked_with(device, |extension| {
        if extension == unreadable {
            Err(BridgeError::new(
                ExtensionErrorCode::Database,
                "database unavailable",
            ))
        } else {
            Ok(grants_for(&[9], device))
        }
    });
    assert!(
        first.shared.closing.is_cancelled(),
        "a revocation that cannot be checked ends the connection"
    );
    assert!(
        !second.shared.closing.is_cancelled(),
        "the extension whose grants could be read keeps its connection"
    );
}
