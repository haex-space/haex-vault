//! A prompt that a backend's host call ends with asks what the frame's own call would ask about
//! (spec 110, FR-005). The shell is the case where that differs from what the extension named:
//! the user is asked about the program's canonical path, the extension is told its own name.
//! Found by the rig scene `extension-backend-close`: the answer was given for the name, the check
//! looked for the path, and the same question came back forever.

#![cfg(unix)]

use serde_json::{json, Value};

use super::test_support::setup;
use crate::extensions::backend::fixtures;
use crate::extensions::bridge::dispatch::call;
use crate::extensions::error::Asks;
use crate::extensions::shell::resolve_program;

fn requests(recorded: &super::test_support::Recorded) -> Vec<Value> {
    recorded
        .0
        .lock()
        .expect("lock")
        .iter()
        .filter(|(event, _)| event == "extension-permission-request")
        .map(|(_, payload)| payload.clone())
        .collect()
}

#[test]
fn a_shell_question_of_a_backend_names_the_canonical_path_not_the_name_it_used() {
    let dir = tempfile::tempdir().expect("dir");
    let canonical = resolve_program("/bin/sh").expect("/bin/sh");
    let link = dir.path().join("my-shell");
    std::os::unix::fs::symlink(&canonical, &link).expect("link");
    let params = json!({ "options": { "shell": link.to_str().expect("utf-8") } }).to_string();
    let s = setup(&fixtures::calls_host("extension_shell_create", &params));

    let outcome = call(
        &s.ctx,
        "extension_backend_call",
        &json!({"operation": "go"}),
    );

    let error = outcome.expect_err("the shell needs a permission");
    assert_eq!(error.code.as_u16(), 1004);
    assert_eq!(
        error.details.as_ref().expect("details")["target"],
        link.to_str().expect("utf-8"),
        "the extension is told the name it gave"
    );
    assert_eq!(
        error.asks.as_deref(),
        Some(&Asks::Target(canonical.to_string_lossy().into_owned())),
        "the question is about the program"
    );
    let asked = requests(&s.recorded);
    assert_eq!(asked.len(), 1, "one question for the user");
    assert_eq!(
        asked[0]["target"],
        canonical.to_string_lossy().as_ref(),
        "the user is asked about the canonical path, as for a frame's own call"
    );
}

#[test]
fn a_question_nobody_can_answer_stays_unasked_for_a_backend_too() {
    // A bare name that is not on `PATH` answers as one that is, but no permission can name it, so
    // nobody is asked (`Asks::Nothing`); the backend path must keep that.
    let params = json!({ "options": { "shell": "no-such-program-haex" } }).to_string();
    let s = setup(&fixtures::calls_host("extension_shell_create", &params));

    let error = call(
        &s.ctx,
        "extension_backend_call",
        &json!({"operation": "go"}),
    )
    .expect_err("a permission is needed");

    assert_eq!(error.code.as_u16(), 1004);
    assert_eq!(error.asks.as_deref(), Some(&Asks::Nothing));
    assert!(requests(&s.recorded).is_empty(), "nobody is asked");
}
