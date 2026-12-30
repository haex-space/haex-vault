//! The pending folder requests of extensions (spec 131, contracts/folder-request.md): answer, cancel,
//! wait limit, the frame's end, unknown ids and protected folders.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use super::super::test_support::{setup, Setup};
use super::*;
use crate::extensions::bridge::dispatch::Emit;

struct Sent(Mutex<Sender<(String, Value)>>);

impl Emit for Sent {
    fn emit(&self, event: &str, payload: Value) {
        let _ = lock_or_recover(&self.0).send((event.to_owned(), payload));
    }
}

const SOON: Duration = Duration::from_secs(5);

fn asker(frame: &str) -> Asker {
    Asker {
        frame: frame.to_owned(),
        extension_id: Uuid::nil(),
    }
}

/// A request of `frame` waiting on its own thread; returns its id too.
fn asked(
    s: &Setup,
    events: &Receiver<(String, Value)>,
    sent: &std::sync::Arc<Sent>,
    frame: &str,
    purpose: Purpose,
) -> (String, thread::JoinHandle<Option<PathBuf>>) {
    let (host, sent, asker) = (s.host.clone(), sent.clone(), asker(frame));
    let call = thread::spawn(move || {
        host.folder_requests
            .ask(sent.as_ref(), asker, purpose, None, None, SOON, || true)
    });
    let (event, payload) = events.recv_timeout(SOON).unwrap();
    assert_eq!(event, FOLDER_REQUEST);
    (payload["requestId"].as_str().unwrap().to_owned(), call)
}

fn channel() -> (std::sync::Arc<Sent>, Receiver<(String, Value)>) {
    let (sender, events) = mpsc::channel();
    (std::sync::Arc::new(Sent(Mutex::new(sender))), events)
}

fn text(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn the_request_says_who_asks_and_for_what_and_every_end_is_announced() {
    let s = setup();
    let (sent, events) = channel();
    let host = s.host.clone();
    let call = thread::spawn(move || {
        host.folder_requests.ask(
            sent.as_ref(),
            asker("f1"),
            Purpose::Save { count: 2 },
            Some("Export"),
            Some("/start"),
            SOON,
            || true,
        )
    });
    let (_, payload) = events.recv_timeout(SOON).unwrap();
    let id = payload["requestId"].as_str().unwrap().to_owned();
    assert_eq!(
        payload,
        json!({
            "requestId": id,
            "frame": "f1",
            "extensionId": Uuid::nil(),
            "purpose": { "kind": "save", "count": 2 },
            "title": "Export",
            "startPath": "/start",
        })
    );
    resolve_choice(&s.host, &id, Some(&text(&s.outside))).unwrap();
    assert_eq!(call.join().unwrap(), Some(s.outside.clone()));
    let (event, payload) = events.recv_timeout(SOON).unwrap();
    assert_eq!(event, FOLDER_ENDED);
    assert_eq!(payload, json!({ "requestId": id, "frame": "f1" }));
}

#[test]
fn a_cancel_and_an_unanswered_request_end_without_a_folder() {
    let s = setup();
    let (sent, events) = channel();
    let (id, call) = asked(&s, &events, &sent, "f1", Purpose::Read);
    resolve_choice(&s.host, &id, None).unwrap();
    assert_eq!(call.join().unwrap(), None);
    assert_eq!(events.recv_timeout(SOON).unwrap().0, FOLDER_ENDED);

    let unanswered = s.host.folder_requests.ask(
        sent.as_ref(),
        asker("f1"),
        Purpose::Read,
        None,
        None,
        Duration::from_millis(40),
        || true,
    );
    assert_eq!(unanswered, None);
}

#[test]
fn the_end_of_the_frame_ends_its_request_only() {
    let s = setup();
    let (sent, events) = channel();
    let (_, first) = asked(&s, &events, &sent, "f1", Purpose::Read);
    let (second_id, second) = asked(&s, &events, &sent, "f2", Purpose::Read);
    assert!(s.host.folder_requests.waits_for(&["f1".to_owned()]));
    s.host.drop_dialogs_of("f1");
    assert_eq!(first.join().unwrap(), None);
    assert!(!s.host.folder_requests.waits_for(&["f1".to_owned()]));
    resolve_choice(&s.host, &second_id, Some(&text(&s.outside))).unwrap();
    assert_eq!(second.join().unwrap(), Some(s.outside.clone()));
}

#[test]
fn a_second_request_of_a_frame_is_not_shown_and_an_unknown_id_is_ignored() {
    let s = setup();
    let (sent, events) = channel();
    let (id, call) = asked(&s, &events, &sent, "f1", Purpose::Read);
    let second = s.host.folder_requests.ask(
        sent.as_ref(),
        asker("f1"),
        Purpose::Read,
        None,
        None,
        SOON,
        || true,
    );
    assert_eq!(second, None);
    assert!(events.try_recv().is_err());
    resolve_choice(&s.host, "unknown", Some(&text(&s.outside))).unwrap();
    resolve_choice(&s.host, &id, None).unwrap();
    assert_eq!(call.join().unwrap(), None);
}

/// `root` holds one of haex-vault's own places, as the home folder does: reading it would reach that
/// place, saving files into it does not.
#[test]
fn a_protected_folder_is_refused_to_the_window_and_the_request_stays_open() {
    let s = setup();
    let (sent, events) = channel();
    let (id, call) = asked(&s, &events, &sent, "f1", Purpose::Read);
    for path in [&s.root, &s.protected] {
        assert!(resolve_choice(&s.host, &id, Some(&text(path))).is_err());
    }
    assert!(s.host.folder_requests.waits_for(&["f1".to_owned()]));
    resolve_choice(&s.host, &id, Some(&text(&s.outside))).unwrap();
    assert_eq!(call.join().unwrap(), Some(s.outside.clone()));
    assert_eq!(events.recv_timeout(SOON).unwrap().0, FOLDER_ENDED);

    let (id, call) = asked(&s, &events, &sent, "f1", Purpose::Save { count: 1 });
    assert!(resolve_choice(&s.host, &id, Some(&text(&s.protected))).is_err());
    resolve_choice(&s.host, &id, Some(&text(&s.root))).unwrap();
    assert_eq!(call.join().unwrap(), Some(s.root.clone()));
}

#[test]
fn a_frame_that_already_closed_gets_no_dialog() {
    let s = setup();
    let (sent, events) = channel();
    let answer = s.host.folder_requests.ask(
        sent.as_ref(),
        asker("f1"),
        Purpose::Read,
        None,
        None,
        SOON,
        || false,
    );
    assert_eq!(answer, None);
    assert!(events.try_recv().is_err());
    assert!(!s.host.folder_requests.waits_for(&["f1".to_owned()]));
}
