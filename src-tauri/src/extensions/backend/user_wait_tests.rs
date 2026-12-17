//! A host call that waits for a person (spec 110, FR-028, research R13): the invocation's clock
//! stands still for the wait, the wait has a bound of its own, and a cancel or the frame's close
//! ends it and takes the question down.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::caller::HostBridge;
use super::clock::InvocationClock;
use super::fixtures;
use super::host_call::SessionBridge;
use super::limits::RunBounds;
use super::test_support::{setup, Setup};
use crate::extensions::fs::dialogs::{DialogRequest, FileDialogs};
use crate::extensions::fs::FsEnvironment;
use crate::files::picked::PickedFile;
use crate::files::test_support::PathOpener;

fn bridge(s: &Setup, wall: Duration, user_wait: Duration) -> (SessionBridge, Arc<AtomicBool>) {
    let cancel = Arc::new(AtomicBool::new(false));
    let bounds = RunBounds {
        user_wait,
        ..RunBounds::DEFAULT
    };
    let clock = Arc::new(InvocationClock::new(Instant::now() + wall));
    let bridge = SessionBridge::with_cancel(&s.ctx, clock, Arc::clone(&cancel), &bounds);
    (bridge, cancel)
}

/// The first event `name` the host emitted, waited for at most three seconds.
fn event(s: &Setup, name: &str) -> Value {
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some((_, payload)) = s
            .recorded
            .0
            .lock()
            .expect("lock")
            .iter()
            .find(|(event, _)| event == name)
        {
            return payload.clone();
        }
        assert!(Instant::now() < until, "no {name} event");
        thread::sleep(Duration::from_millis(5));
    }
}

fn class_of(error: &str) -> String {
    let error: Value = serde_json::from_str(error).expect("an error is JSON");
    error["details"]["class"]
        .as_str()
        .expect("a class")
        .to_owned()
}

fn confirm() -> String {
    json!({"message": "Sure?"}).to_string()
}

#[test]
fn a_dialog_answered_after_the_wall_clock_returns_the_answer() {
    let s = setup(&fixtures::echo());
    let (mut bridge, _cancel) = bridge(&s, Duration::from_millis(200), Duration::from_secs(10));
    let host = Arc::clone(&s.ctx.host);
    let answered = {
        let recorded = Arc::clone(&s.recorded);
        thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(3);
            let id = loop {
                let found = recorded
                    .0
                    .lock()
                    .expect("lock")
                    .iter()
                    .find(|(event, _)| event == "extension-dialog-request")
                    .map(|(_, payload)| payload["requestId"].as_str().unwrap().to_owned());
                if let Some(id) = found {
                    break id;
                }
                assert!(Instant::now() < until);
                thread::sleep(Duration::from_millis(5));
            };
            // Well past the 200 ms of the wall clock.
            thread::sleep(Duration::from_millis(500));
            host.resolve_dialog(&id, true);
        })
    };
    let result = bridge.call("extension_dialog_confirm", &confirm());
    answered.join().expect("answerer");
    assert_eq!(result, Ok("true".to_owned()));
}

#[test]
fn a_cancel_ends_an_open_dialog_at_once_and_takes_the_question_down() {
    let s = setup(&fixtures::echo());
    let (mut bridge, cancel) = bridge(&s, Duration::from_secs(30), Duration::from_secs(30));
    let canceller = {
        let recorded = Arc::clone(&s.recorded);
        let cancel = Arc::clone(&cancel);
        thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(3);
            while !recorded
                .0
                .lock()
                .expect("lock")
                .iter()
                .any(|(event, _)| event == "extension-dialog-request")
            {
                assert!(Instant::now() < until);
                thread::sleep(Duration::from_millis(5));
            }
            cancel.store(true, Ordering::Release);
        })
    };
    let began = Instant::now();
    let result = bridge.call("extension_dialog_confirm", &confirm());
    canceller.join().expect("canceller");
    assert_eq!(class_of(&result.expect_err("cancelled")), "cancelled");
    assert!(began.elapsed() < Duration::from_secs(2));
    // The worker withdraws the question and frees the frame's one dialog place.
    let ended = event(&s, "extension-dialog-ended");
    assert_eq!(ended["frame"], json!(s.ctx.session.frame));
    let (tx, _rx) = std::sync::mpsc::channel();
    assert!(
        s.ctx.host.open_dialog("another", &s.ctx.session.frame, tx),
        "no dialog is left pending for the frame"
    );
}

#[test]
fn closing_the_frame_ends_the_call_and_withdraws_the_dialog() {
    let s = setup(&fixtures::echo());
    let (mut bridge, _cancel) = bridge(&s, Duration::from_secs(30), Duration::from_secs(30));
    let closer = {
        let (host, frame) = (Arc::clone(&s.ctx.host), s.ctx.session.frame.clone());
        let recorded = Arc::clone(&s.recorded);
        thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(3);
            while !recorded
                .0
                .lock()
                .expect("lock")
                .iter()
                .any(|(event, _)| event == "extension-dialog-request")
            {
                assert!(Instant::now() < until);
                thread::sleep(Duration::from_millis(5));
            }
            // What the frame's close does: the session ends and its dialogs are dropped.
            host.frames.close(&frame);
            host.drop_dialogs_of(&frame);
        })
    };
    let result = bridge.call("extension_dialog_confirm", &confirm());
    closer.join().expect("closer");
    assert_eq!(class_of(&result.expect_err("cancelled")), "cancelled");
    event(&s, "extension-dialog-ended");
}

/// A picker that never answers until the test lets it.
struct StuckPicker {
    release: Arc<AtomicBool>,
    asked: Mutex<usize>,
}

impl StuckPicker {
    fn wait(&self) {
        *self.asked.lock().expect("lock") += 1;
        while !self.release.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl FileDialogs for StuckPicker {
    fn save(&self, _: DialogRequest) -> Option<PickedFile> {
        self.wait();
        None
    }
    fn pick_folder(&self, _: DialogRequest) -> Option<PathBuf> {
        self.wait();
        // The late answer of a person: it must not reach anyone.
        Some(PathBuf::from("/late"))
    }
    fn pick_files(&self, _: DialogRequest) -> Option<Vec<PickedFile>> {
        self.wait();
        None
    }
    fn open(&self, _: &std::path::Path) -> Result<(), String> {
        Ok(())
    }
    fn offer_pass(&self, _: &str, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn a_picker_that_never_answers_ends_at_the_user_wait_bound_and_its_late_answer_is_dropped() {
    let s = setup(&fixtures::echo());
    let base = tempfile::tempdir().expect("a folder");
    let release = Arc::new(AtomicBool::new(false));
    let picker = Arc::new(StuckPicker {
        release: Arc::clone(&release),
        asked: Mutex::new(0),
    });
    s.ctx.host.fs.set_environment(FsEnvironment {
        denied: crate::files::local::OwnPlaces::new(vec![]),
        known: vec![],
        dialogs: Arc::clone(&picker) as Arc<dyn FileDialogs>,
        scratch: base.path().join("scratch"),
        free_paths: true,
        opener: Arc::new(PathOpener {
            roots: None,
            documents: None,
        }),
    });
    let (mut bridge, _cancel) = bridge(&s, Duration::from_millis(200), Duration::from_millis(300));
    let began = Instant::now();
    let result = bridge.call("extension_filesystem_select_folder", "{}");
    // Past the 200 ms of the wall clock, at the 300 ms of the user-wait bound.
    assert!(
        began.elapsed() >= Duration::from_millis(290),
        "{:?}",
        began.elapsed()
    );
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(class_of(&result.expect_err("timeout")), "timeout");

    // The person answers late; the answer changes nothing for the next call.
    release.store(true, Ordering::Release);
    thread::sleep(Duration::from_millis(100));
    let (mut next, _cancel) = bridge_for(&s);
    let again = next.call("extension_filesystem_select_folder", "{}");
    assert!(
        !again
            .as_ref()
            .err()
            .is_some_and(|e| e.contains("\"timeout\"")),
        "the next call has its own answer: {again:?}"
    );
    assert_eq!(*picker.asked.lock().expect("lock"), 2);
}

fn bridge_for(s: &Setup) -> (SessionBridge, Arc<AtomicBool>) {
    bridge(s, Duration::from_secs(10), Duration::from_secs(10))
}
