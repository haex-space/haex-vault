//! A connection ends when its owner does (spec 123 US5): the frame is closed or loads a new
//! page, the extension is deactivated, removed or unloaded, its `connect` grant is withdrawn, or
//! the vault closes. Each time the server sees the connection close within two seconds, a
//! handshake that is still running is cancelled and returns no handle, and no event of the
//! handle reaches any frame afterwards.

use std::time::Duration;

use haex_crdt::rusqlite::params;
use serde_json::json;
use uuid::Uuid;

use super::test_support::{code, setup, Behavior, Server, Setup};
use crate::extensions::bridge::dispatch::{call, CallContext};
use crate::extensions::commands::permissions::{remove, PermissionRemoveArgs};
use crate::extensions::dev_clear::unload_and_release;
use crate::extensions::permissions::store::rows_of;
use crate::extensions::permissions::WebRequest;
use crate::extensions::registry::lifecycle::end_running;
use crate::extensions::registry::remove::{remove as remove_extension, set_enabled};

const SEND: &str = "extension_web_socket_send";
const CLOSE_EVENT: &str = "web:socket-close";
/// The time the spec allows an end to take.
const WITHIN: Duration = Duration::from_millis(10_000);

/// The handle is not found. For a deactivated extension every call answers 8002 before it looks
/// at the handle, so the registry is asked as well.
fn is_gone(s: &Setup, ctx: &CallContext, handle: &str) -> bool {
    let sent = call(
        ctx,
        SEND,
        &json!({ "handle": handle, "kind": "text", "data": "x" }),
    );
    let registered = s
        .host
        .sockets
        .get(ctx.session.extension_id, &ctx.session.frame, handle)
        .is_some();
    matches!(code(&sent), 1001 | 8002) && !registered
}

/// After an end: the server saw the close frame ("going away") within the time, the handle is
/// gone, and nothing more reaches the frame.
fn assert_ended(s: &Setup, server: &Server, ctx: &CallContext, handle: &str, what: &str) {
    let frame = &ctx.session.frame;
    let events = s.recorded.all_of(frame).len();
    let seen = server.wait_ended(1, WITHIN);
    assert_eq!(
        seen,
        Some(Some(1001)),
        "{what}: how the server saw the connection end (None: no end within {WITHIN:?})"
    );
    assert!(is_gone(s, ctx, handle), "{what}: the handle still answers");
    std::thread::sleep(Duration::from_millis(300));
    let after = s.recorded.all_of(frame);
    assert_eq!(
        after.len(),
        events,
        "{what}: events reached the frame after the end: {:?}",
        &after[events.min(after.len())..]
    );
}

/// A revoked grant drops the transport without flushing bytes buffered by a pending send.
fn assert_revoked(s: &Setup, server: &Server, ctx: &CallContext, handle: &str) {
    let frame = &ctx.session.frame;
    let events = s.recorded.all_of(frame).len();
    assert_eq!(
        server.wait_ended(1, WITHIN),
        Some(None),
        "a revoked connection closes without flushing the WebSocket sink"
    );
    assert!(is_gone(s, ctx, handle), "the handle still answers");
    std::thread::sleep(Duration::from_millis(300));
    let after = s.recorded.all_of(frame);
    assert_eq!(
        after.len(),
        events,
        "events reached the frame after its grant was withdrawn"
    );
}

fn opened(s: &Setup) -> (Server, String) {
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    (server, handle)
}

/// Withdraws the `connect` grant the way the settings do, and lets the host notice (the vault's
/// change report calls this).
fn withdraw(s: &Setup, ctx: &CallContext) {
    let extension = ctx.session.extension_id;
    let row = s
        .vault
        .read_blocking(move |q| rows_of(q, extension).map_err(Into::into))
        .unwrap()
        .into_iter()
        .find(|r| r.kind == "web" && r.action == "connect")
        .expect("a connect grant");
    remove(
        &s.vault,
        &s.host,
        ctx.device,
        PermissionRemoveArgs {
            extension_id: extension.to_string(),
            permission_id: Some(row.id.to_string()),
            temporary_key: None,
        },
    )
    .unwrap();
    s.host.sockets.end_revoked(&s.vault, &s.host, ctx.device);
}

#[test]
fn a_closed_tab_ends_its_connection_and_leaves_the_other_tabs_alone() {
    let s = setup();
    let (server, handle) = opened(&s);
    let second = s.another_frame(&s.notes);
    let own = s.open(&second, &server);
    s.host.frames.close(&second.session.frame);
    s.host.sockets.end_frame(&second.session.frame);
    assert_eq!(
        server.wait_ended(1, WITHIN),
        Some(Some(1001)),
        "the second tab's connection"
    );
    assert!(is_gone(&s, &second, &own), "the closed tab's handle");
    let sent = call(
        &s.notes,
        SEND,
        &json!({ "handle": handle, "kind": "text", "data": "still" }),
    );
    assert_eq!(
        code(&sent),
        0,
        "the first tab's connection is not the last frame's: {sent:?}"
    );
    s.host.frames.close(&s.notes.session.frame);
    s.host.sockets.end_frame(&s.notes.session.frame);
    assert_eq!(
        server.wait_ended(2, WITHIN).map(|c| c.is_some()),
        Some(true),
        "now the first one too"
    );
}

#[test]
fn a_page_that_loads_anew_ends_its_connections() {
    let s = setup();
    let (server, handle) = opened(&s);
    s.host.sockets.end_frame(&s.notes.session.frame);
    assert_ended(&s, &server, &s.notes, &handle, "page reloaded");
}

/// The end can reach the writer at any point of its loop, also between its look at the end and
/// its look at the queue, which the end closes too: the server must get the close frame anyway.
/// Only some connections hit that point, so many are ended right after they opened.
#[test]
fn a_connection_ended_right_after_it_opened_still_sends_the_close_frame() {
    const ROUNDS: usize = 200;
    let s = setup();
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    let without: Vec<(usize, Option<Option<u16>>)> = (1..=ROUNDS)
        .filter_map(|round| {
            s.open(&s.notes, &server);
            s.host.sockets.end_frame(&s.notes.session.frame);
            let seen = server.wait_ended(round, WITHIN);
            (seen != Some(Some(1001))).then_some((round, seen))
        })
        .collect();
    assert!(
        without.is_empty(),
        "{} of {ROUNDS} connections ended without the close frame (round, what the server saw): \
         {without:?}",
        without.len()
    );
}

#[test]
fn a_deactivated_extension_ends_its_connections() {
    let s = setup();
    let (server, handle) = opened(&s);
    set_enabled(&s.vault, s.notes.session.extension_id, false, 3).unwrap();
    end_running(&s.host, s.notes.session.extension_id);
    assert_ended(&s, &server, &s.notes, &handle, "extension deactivated");
}

#[test]
fn a_removed_extension_ends_its_connections() {
    let s = setup();
    let (server, handle) = opened(&s);
    remove_extension(&s.vault, s.notes.session.extension_id, false, 3).unwrap();
    end_running(&s.host, s.notes.session.extension_id);
    assert_ended(&s, &server, &s.notes, &handle, "extension removed");
}

#[test]
fn an_unloaded_development_extension_ends_its_connections() {
    let s = setup();
    let id = Uuid::new_v4();
    let device = s.notes.device;
    let (extension, device_id) = (id.to_string(), device.to_string());
    s.vault
        .write_blocking(move |tx| {
            tx.execute(
                "INSERT INTO dev_extensions_no_sync \
                 (id, public_key, name, display_name, enabled, vault_device_uuid, project_path, \
                 dev_url, installed_at, updated_at) \
                 VALUES (?1, ?2, 'demo', 'Demo', 1, ?3, '/tmp/demo', 'http://localhost:5199', 0, 0)",
                params![extension, "00".repeat(32), device_id],
            )
            .map(drop)
        })
        .unwrap();
    let request = WebRequest::parse_socket("ws://127.0.0.1:9/").unwrap();
    let opening = s
        .host
        .sockets
        .begin(s.host.sockets.epoch(), id, "dev-tab", request)
        .expect("room");
    unload_and_release(&s.vault, &s.host, device, id).unwrap();
    assert!(
        opening.shared.closing.is_cancelled(),
        "the connection of the unloaded development version was not ended"
    );
    assert_eq!(s.host.sockets.count_of(id), 0, "its entry is gone");
}

#[test]
fn a_withdrawn_connect_grant_ends_its_connections() {
    let s = setup();
    let (server, handle) = opened(&s);
    withdraw(&s, &s.notes);
    assert_revoked(&s, &server, &s.notes, &handle);
    let reopened = s.open_with(&s.notes, json!({ "url": server.url() }));
    assert_eq!(
        code(&reopened),
        1004,
        "the question comes back: {reopened:?}"
    );
}

#[test]
fn the_close_of_the_vault_ends_every_connection() {
    let s = setup();
    let (server, handle) = opened(&s);
    s.host.end_all_running();
    assert_ended(&s, &server, &s.notes, &handle, "vault closed");
}

/// What the `open` call on its thread answered.
type Answer = Result<serde_json::Value, crate::extensions::error::BridgeError>;

/// Runs `open` on a thread against a server that never answers the handshake; the answer comes
/// through the channel.
fn opening_against_silence(s: &Setup) -> (Server, std::sync::mpsc::Receiver<Answer>) {
    let server = Server::start(Behavior::Silent);
    s.allow(&s.notes, server.port);
    let (ctx, url) = (s.notes.clone(), server.url());
    let (sender, answers) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(call(
            &ctx,
            "extension_web_socket_open",
            &json!({ "url": url }),
        ));
    });
    assert!(
        server.wait_connected(1, WITHIN),
        "the host never connected to the server"
    );
    (server, answers)
}

/// The open call returns no handle, the server sees the TCP connection close, no entry is left.
/// The answer is awaited for as long as a cancellation may take: the call's own time-out of 30 s
/// would otherwise look like one.
fn assert_handshake_cancelled(
    s: &Setup,
    server: &Server,
    answers: std::sync::mpsc::Receiver<Answer>,
    what: &str,
) {
    let answer = answers
        .recv_timeout(WITHIN)
        .unwrap_or_else(|_| panic!("{what}: the open call was not cancelled within {WITHIN:?}"));
    assert!(answer.is_err(), "{what}: a handle was returned: {answer:?}");
    assert_eq!(
        server.wait_ended(1, WITHIN),
        Some(None),
        "{what}: the server saw the TCP connection close without a WebSocket close"
    );
    assert_eq!(
        s.host.sockets.count_of(s.notes.session.extension_id),
        0,
        "{what}: an entry is left"
    );
}

#[test]
fn a_closed_tab_cancels_a_handshake_that_never_answers() {
    let s = setup();
    let (server, thread) = opening_against_silence(&s);
    s.host.sockets.end_frame(&s.notes.session.frame);
    assert_handshake_cancelled(&s, &server, thread, "frame closed during the handshake");
}

#[test]
fn a_removed_extension_cancels_a_handshake_that_never_answers() {
    let s = setup();
    let (server, thread) = opening_against_silence(&s);
    end_running(&s.host, s.notes.session.extension_id);
    assert_handshake_cancelled(
        &s,
        &server,
        thread,
        "extension removed during the handshake",
    );
}

#[test]
fn a_withdrawn_grant_cancels_a_handshake_that_never_answers() {
    let s = setup();
    let (server, thread) = opening_against_silence(&s);
    withdraw(&s, &s.notes);
    assert_handshake_cancelled(&s, &server, thread, "grant withdrawn during the handshake");
}

#[test]
fn a_close_of_the_server_reaches_the_frame_with_its_code_and_a_dropped_connection_gives_1006() {
    let s = setup();
    let closing = Server::start(Behavior::CloseWith(4001));
    let dropping = Server::start(Behavior::Drop);
    for server in [&closing, &dropping] {
        s.allow(&s.notes, server.port);
    }
    let (first, second) = (s.open(&s.notes, &closing), s.open(&s.notes, &dropping));
    let frame = s.notes.session.frame.clone();
    for handle in [&first, &second] {
        s.recorded.wait_until("a close event", || {
            !s.recorded.of(&frame, CLOSE_EVENT, handle).is_empty()
        });
    }
    let ended = s.recorded.of(&frame, CLOSE_EVENT, &first);
    assert_eq!(
        (ended[0]["code"].clone(), ended[0]["reason"].clone()),
        (json!(4001), json!("bye")),
        "{ended:?}"
    );
    let dropped = s.recorded.of(&frame, CLOSE_EVENT, &second);
    assert_eq!(
        dropped[0]["code"], 1006,
        "a connection dropped without a close frame: {dropped:?}"
    );
    for handle in [&first, &second] {
        assert_eq!(
            s.recorded.of(&frame, CLOSE_EVENT, handle).len(),
            1,
            "the close event is the last and only one"
        );
        s.recorded
            .wait_until("the handle is gone", || is_gone(&s, &s.notes, handle));
    }
}

#[test]
fn the_extension_closes_with_its_code_and_hears_the_answer() {
    let s = setup();
    let (server, handle) = opened(&s);
    call(
        &s.notes,
        "extension_web_socket_close",
        &json!({ "handle": handle, "code": 4000, "reason": "done" }),
    )
    .unwrap();
    assert_eq!(
        server.wait_ended(1, WITHIN),
        Some(Some(4000)),
        "the code the server saw"
    );
    let frame = s.notes.session.frame.clone();
    s.recorded.wait_until("the close event", || {
        !s.recorded.of(&frame, CLOSE_EVENT, &handle).is_empty()
    });
    // Once closed the handle is gone: a second close finds nothing, and so does an invalid code.
    let close = |params: serde_json::Value| call(&s.notes, "extension_web_socket_close", &params);
    s.recorded.wait_until("the handle is gone", || {
        code(&close(json!({ "handle": handle }))) == 1001
    });
    let invalid = close(json!({ "handle": handle, "code": 1001 }));
    assert_eq!(
        code(&invalid),
        1001,
        "a closed handle is not found, whatever else is wrong: {invalid:?}"
    );
}

#[test]
fn a_close_that_the_peer_never_answers_is_a_drop_not_the_code_the_extension_asked_for() {
    let s = setup();
    let server = Server::start(Behavior::Deaf);
    s.allow(&s.notes, server.port);
    let handle = s.open(&s.notes, &server);
    call(
        &s.notes,
        "extension_web_socket_close",
        &json!({ "handle": handle, "code": 1000 }),
    )
    .unwrap();
    let frame = s.notes.session.frame.clone();
    s.recorded.wait_until("the close event", || {
        !s.recorded.of(&frame, CLOSE_EVENT, &handle).is_empty()
    });
    assert_eq!(
        s.recorded.of(&frame, CLOSE_EVENT, &handle)[0]["code"],
        1006,
        "a peer that sent no close frame"
    );
}

#[test]
fn a_call_that_began_before_its_frame_ended_registers_nothing() {
    let s = setup();
    let (id, frame) = (s.notes.session.extension_id, s.notes.session.frame.clone());
    let request = WebRequest::parse_socket("ws://127.0.0.1:9/").unwrap();
    let epoch = s.host.sockets.epoch();
    s.host.sockets.end_frame(&frame);
    assert!(
        s.host
            .sockets
            .begin(epoch, id, &frame, request.clone())
            .is_err(),
        "the frame was ended after the call began"
    );
    let other = s.host.sockets.begin(epoch, id, "another-frame", request);
    assert!(other.is_ok(), "another frame is not affected");
    assert_eq!(s.host.sockets.count_of(id), 1);
}
