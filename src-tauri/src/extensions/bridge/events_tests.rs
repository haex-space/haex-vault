//! `emit_to_frame` reaches one frame only (spec 123 R7).

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use uuid::Uuid;

use super::*;

#[derive(Default)]
struct Sent(Mutex<Vec<Value>>);

impl Emit for Sent {
    fn emit(&self, _event: &str, payload: Value) {
        self.0.lock().unwrap().push(payload);
    }
}

#[test]
fn only_the_named_frame_of_the_extension_receives_the_event() {
    let host = ExtensionHost::default();
    let (ours, theirs, bundle) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let first = host.frames.open(ours, bundle, "tab-1");
    let second = host.frames.open(ours, bundle, "tab-2");
    let foreign = host.frames.open(theirs, bundle, "tab-3");
    let sent = Arc::new(Sent::default());
    let data = json!({ "handle": "h" });

    assert!(emit_to_frame(
        &*sent,
        &host,
        ours,
        &first.frame,
        "web:socket-message",
        &data
    ));
    let got = sent.0.lock().unwrap().clone();
    let frames: Vec<&str> = got.iter().filter_map(|p| p["frame"].as_str()).collect();
    assert_eq!(
        frames,
        [first.frame.as_str()],
        "frames that got it; the others were {:?}",
        [&second.frame, &foreign.frame]
    );
    assert_eq!(got[0]["type"], "web:socket-message");
    assert_eq!(got[0]["data"], data);

    // A frame that belongs to another extension is not reached by naming it with this one's id,
    // and a frame that is not open gets nothing.
    assert!(!emit_to_frame(
        &*sent,
        &host,
        ours,
        &foreign.frame,
        "t",
        &data
    ));
    assert!(!emit_to_frame(
        &*sent,
        &host,
        ours,
        "no-such-frame",
        "t",
        &data
    ));
    assert_eq!(sent.0.lock().unwrap().len(), 1, "nothing more was sent");
}
