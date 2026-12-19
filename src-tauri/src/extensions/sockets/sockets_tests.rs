//! A WebSocket through the bridge (spec 123 US1): permission, messages in both directions,
//! sub-protocols, headers, redirects and who may use a handle. Every message names what the test
//! saw: the answer's code, the events, what the server received.

use base64::Engine;
use serde_json::{json, Value};

use super::test_support::{code, setup, Behavior, Server, Setup};
use crate::extensions::bridge::dispatch::{call, CallContext};

const SEND: &str = "extension_web_socket_send";
const ACK: &str = "extension_web_socket_ack";
const CLOSE: &str = "extension_web_socket_close";
const MESSAGE: &str = "web:socket-message";

fn send(
    ctx: &CallContext,
    handle: &str,
    kind: &str,
    data: &str,
) -> Result<Value, crate::extensions::error::BridgeError> {
    call(
        ctx,
        SEND,
        &json!({ "handle": handle, "kind": kind, "data": data }),
    )
}

/// Waits for `count` messages of `handle` to reach `ctx`'s frame; acknowledges each as it goes.
fn received(s: &Setup, ctx: &CallContext, handle: &str, count: usize) -> Vec<Value> {
    let frame = ctx.session.frame.clone();
    let mut acked = 0;
    s.recorded
        .wait_until(&format!("{count} messages of {handle}"), || {
            let got = s.recorded.of(&frame, MESSAGE, handle).len();
            if got > acked {
                call(ctx, ACK, &json!({ "handle": handle, "count": got - acked })).unwrap();
                acked = got;
            }
            got >= count
        });
    s.recorded.of(&frame, MESSAGE, handle)
}

#[test]
fn without_a_grant_the_question_names_the_address_and_repeats() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    let params = json!({ "url": server.url() });
    let target = format!("loopback+http://127.0.0.1:{}/*", server.port);
    for round in 1..=2 {
        let error = s.open_with(&s.notes, params.clone()).unwrap_err();
        assert_eq!(error.code.as_u16(), 1004, "round {round}: {error:?}");
        let details = error.details.clone().expect("details");
        assert_eq!(details["resourceType"], "web", "round {round}: {details}");
        assert_eq!(details["action"], "connect", "round {round}: {details}");
        assert_eq!(
            details["target"],
            target.as_str(),
            "round {round}: {details}"
        );
        assert_eq!(
            details["addressClass"], "loopback",
            "round {round}: {details}"
        );
    }
    assert_eq!(
        server
            .seen
            .connections
            .load(std::sync::atomic::Ordering::SeqCst),
        0,
        "nothing connected before an answer"
    );
    // One question for both rounds, and it carries what the dialog warns with.
    let questions = s.recorded.named("extension-permission-request");
    assert_eq!(questions.len(), 1, "{questions:?}");
    assert_eq!(questions[0]["target"], target.as_str(), "{questions:?}");
    assert_eq!(questions[0]["addressClass"], "loopback", "{questions:?}");
    assert_eq!(questions[0]["allPorts"], false, "{questions:?}");
    assert_eq!(questions[0]["deviceScoped"], true, "{questions:?}");
}

#[test]
fn get_and_post_or_a_star_do_not_allow_a_socket() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    let origin = format!("loopback+http://127.0.0.1:{}/*", server.port);
    s.grant(&s.notes, "GET", &origin, "granted");
    s.grant(&s.notes, "POST", &origin, "granted");
    let with_methods = s.open_with(&s.notes, json!({ "url": server.url() }));
    assert_eq!(code(&with_methods), 1004, "GET and POST: {with_methods:?}");
    s.grant(&s.notes, "*", &origin, "granted");
    let with_star = s.open_with(&s.notes, json!({ "url": server.url() }));
    assert_eq!(code(&with_star), 1004, "*: {with_star:?}");
    assert_eq!(
        server
            .seen
            .connections
            .load(std::sync::atomic::Ordering::SeqCst),
        0,
        "no connection without `connect`"
    );
}

#[test]
fn a_granted_socket_carries_text_and_binary_in_order_both_ways() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    let opened = s
        .open_with(&s.notes, json!({ "url": server.url() }))
        .unwrap();
    let handle = opened["handle"].as_str().unwrap().to_owned();
    assert_eq!(
        opened["protocol"], "",
        "no sub-protocol was offered: {opened}"
    );

    let binary = base64::engine::general_purpose::STANDARD.encode([0u8, 1, 2, 255]);
    for round in 0..5 {
        send(&s.notes, &handle, "text", &format!("hello {round}")).unwrap();
        send(&s.notes, &handle, "binary", &binary).unwrap();
    }
    let got = received(&s, &s.notes, &handle, 10);
    let summary: Vec<(String, String)> = got
        .iter()
        .map(|d| {
            (
                d["kind"].as_str().unwrap().to_owned(),
                d["data"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let expected: Vec<(String, String)> = (0..5)
        .flat_map(|round| {
            [
                ("text".to_owned(), format!("hello {round}")),
                ("binary".to_owned(), binary.clone()),
            ]
        })
        .collect();
    assert_eq!(summary, expected, "kind and data as the echo returned them");
    assert!(
        got.iter().all(|d| d["handle"] == handle.as_str()),
        "every event names the handle: {got:?}"
    );
    assert_eq!(
        server.seen.received.lock().unwrap().len(),
        10,
        "what the server received"
    );
}

#[test]
fn a_ws_address_needs_the_http_form_of_the_grant_and_wss_the_https_form() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    s.grant(
        &s.notes,
        "connect",
        &format!("loopback+https://127.0.0.1:{}/*", server.port),
        "granted",
    );
    let wrong = s.open_with(&s.notes, json!({ "url": server.url() }));
    assert_eq!(
        code(&wrong),
        1004,
        "a `ws` address under an `https` grant: {wrong:?}"
    );
    s.allow(&s.notes, server.port);
    let right = s.open_with(&s.notes, json!({ "url": server.url() }));
    assert_eq!(
        code(&right),
        0,
        "a `ws` address under an `http` grant: {right:?}"
    );
}

#[test]
fn another_scheme_or_a_bad_offer_is_invalid_input() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    let url = server.url();
    let http = url.replace("ws://", "http://");
    let too_many: Vec<String> = (0..17).map(|n| format!("p{n}")).collect();
    let long = "x".repeat(65);
    let cases = [
        ("an http address", json!({ "url": http })),
        ("a bad url", json!({ "url": "not an address" })),
        ("17 protocols", json!({ "url": url, "protocols": too_many })),
        (
            "a token of 65 bytes",
            json!({ "url": url, "protocols": [long] }),
        ),
        (
            "a token with a space",
            json!({ "url": url, "protocols": ["a b"] }),
        ),
        (
            "the origin header",
            json!({ "url": url, "headers": { "Origin": "https://x.test" } }),
        ),
        (
            "the key header",
            json!({ "url": url, "headers": { "Sec-WebSocket-Key": "AAAA" } }),
        ),
        (
            "the protocol header",
            json!({ "url": url, "headers": { "sec-websocket-protocol": "a" } }),
        ),
        (
            "the upgrade header",
            json!({ "url": url, "headers": { "Upgrade": "websocket" } }),
        ),
    ];
    for (what, params) in cases {
        let answer = s.open_with(&s.notes, params);
        assert_eq!(code(&answer), 3001, "{what}: {answer:?}");
    }
    assert_eq!(
        server
            .seen
            .connections
            .load(std::sync::atomic::Ordering::SeqCst),
        0,
        "no connection for invalid input"
    );
}

#[test]
fn an_extensions_headers_reach_the_server_and_the_host_sends_no_origin() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    s.open_with(
        &s.notes,
        json!({ "url": server.url(), "headers": { "X-Probe": "on", "Authorization": "Bearer t" } }),
    )
    .unwrap();
    let headers = server.seen.headers.lock().unwrap()[0].clone();
    let value = |name: &str| {
        headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(
        value("x-probe").as_deref(),
        Some("on"),
        "headers seen: {headers:?}"
    );
    assert_eq!(
        value("authorization").as_deref(),
        Some("Bearer t"),
        "headers seen: {headers:?}"
    );
    assert_eq!(
        value("origin"),
        None,
        "the host sends no Origin: {headers:?}"
    );
}

#[test]
fn a_sub_protocol_is_chosen_by_the_server_and_one_not_offered_fails() {
    let s = setup();
    let choosing = Server::start(Behavior::Choose("b"));
    s.allow(&s.notes, choosing.port);
    let opened = s
        .open_with(
            &s.notes,
            json!({ "url": choosing.url(), "protocols": ["a", "b"] }),
        )
        .unwrap();
    assert_eq!(opened["protocol"], "b", "the server's choice: {opened}");
    let not_offered = s.open_with(
        &s.notes,
        json!({ "url": choosing.url(), "protocols": ["a"] }),
    );
    let error = not_offered.unwrap_err();
    assert_eq!(
        error.code.as_u16(),
        2005,
        "a choice that was not offered: {error:?}"
    );
    assert_eq!(error.details.unwrap()["reason"], "handshake_failed");
}

#[test]
fn a_server_that_chooses_no_sub_protocol_still_opens() {
    let s = setup();
    let silent_about_it = Server::start(Behavior::Echo);
    s.allow(&s.notes, silent_about_it.port);
    let opened = s
        .open_with(
            &s.notes,
            json!({ "url": silent_about_it.url(), "protocols": ["a", "b"] }),
        )
        .unwrap();
    assert_eq!(
        opened["protocol"], "",
        "no choice is an empty protocol: {opened}"
    );
}

#[test]
fn a_redirect_is_followed_and_its_target_checked_again() {
    let s = setup();
    let target = Server::start(Behavior::Echo);
    let redirecting = Server::start(Behavior::Redirect(target.port));
    s.allow(&s.notes, redirecting.port);

    // The first server is allowed, the second is not: the redirect raises the question for it.
    let asked = s
        .open_with(&s.notes, json!({ "url": redirecting.url() }))
        .unwrap_err();
    assert_eq!(asked.code.as_u16(), 1004, "{asked:?}");
    assert_eq!(
        asked.details.unwrap()["target"],
        format!("loopback+http://127.0.0.1:{}/*", target.port).as_str(),
        "the question is about the redirect target"
    );
    assert_eq!(
        target
            .seen
            .connections
            .load(std::sync::atomic::Ordering::SeqCst),
        0,
        "nothing connected to the target before it was allowed"
    );

    s.allow(&s.notes, target.port);
    let handle = s.open(&s.notes, &redirecting);
    send(&s.notes, &handle, "text", "via redirect").unwrap();
    let got = received(&s, &s.notes, &handle, 1);
    assert_eq!(
        got[0]["data"], "via redirect",
        "echoed by the target: {got:?}"
    );
}

#[test]
fn a_redirect_that_changes_the_origin_drops_the_credentials() {
    let s = setup();
    let target = Server::start(Behavior::Echo);
    let redirecting = Server::start(Behavior::Redirect(target.port));
    s.allow(&s.notes, redirecting.port);
    s.allow(&s.notes, target.port);
    s.open_with(
        &s.notes,
        json!({ "url": redirecting.url(), "headers": { "Authorization": "Bearer t", "X-Probe": "on" } }),
    )
    .unwrap();
    let names = |server: &Server| -> Vec<String> {
        server.seen.headers.lock().unwrap()[0]
            .iter()
            .map(|(n, _)| n.clone())
            .collect()
    };
    assert!(
        names(&redirecting).contains(&"authorization".to_owned()),
        "{:?}",
        names(&redirecting)
    );
    let after = names(&target);
    assert!(
        !after.contains(&"authorization".to_owned()),
        "the credential went on: {after:?}"
    );
    assert!(
        after.contains(&"x-probe".to_owned()),
        "other headers stay: {after:?}"
    );
}

#[test]
fn another_frame_or_extension_finds_nothing_and_the_answer_is_the_same_as_for_a_closed_handle() {
    let s = setup();
    let server = Server::start(Behavior::Echo);
    s.allow(&s.notes, server.port);
    s.allow(&s.minimal, server.port);
    let handle = s.open(&s.notes, &server);
    let second_frame = s.another_frame(&s.notes);

    let closed = s.open(&s.notes, &server);
    call(&s.notes, CLOSE, &json!({ "handle": closed })).unwrap();
    s.recorded.wait_until("the closed handle is gone", || {
        code(&send(&s.notes, &closed, "text", "x")) == 1001
    });
    let missing = send(&s.notes, &closed, "text", "x").unwrap_err();

    for (who, ctx) in [
        ("another frame", &second_frame),
        ("another extension", &s.minimal),
    ] {
        for method in [SEND, ACK, CLOSE] {
            let params = json!({ "handle": handle, "kind": "text", "data": "x", "count": 1 });
            let answer = call(ctx, method, &params).unwrap_err();
            assert_eq!(
                (answer.code, answer.message.clone()),
                (missing.code, missing.message.clone()),
                "{who} calling {method} must get the answer of a missing handle"
            );
        }
    }
    // The owner still has its connection.
    send(&s.notes, &handle, "text", "still mine").unwrap();
    let got = received(&s, &s.notes, &handle, 1);
    assert_eq!(got[0]["data"], "still mine", "{got:?}");
    assert!(
        s.recorded
            .of(&second_frame.session.frame, MESSAGE, &handle)
            .is_empty(),
        "the second frame got an event of a handle it does not own"
    );
}
