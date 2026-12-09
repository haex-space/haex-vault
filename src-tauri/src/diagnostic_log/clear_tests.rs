//! Emptying the log (spec 112 T031): after it no old line is in any file, and the next line goes to a
//! fresh file.

use std::fs;

use log::Level;

use super::super::level::LogLevel;
use super::super::rotation::{Limits, RotatingFile};
use super::super::sink::DiagnosticSink;

fn all_text(folder: &std::path::Path) -> String {
    let mut text = String::new();
    for entry in fs::read_dir(folder).expect("folder") {
        let path = entry.expect("entry").path();
        text.push_str(&fs::read_to_string(&path).unwrap_or_default());
    }
    text
}

#[test]
fn a_rotating_file_that_is_cleared_holds_no_old_line_and_goes_on() {
    let dir = tempfile::tempdir().expect("dir");
    let limits = Limits {
        bytes: 64,
        files: 3,
    };
    let mut file = RotatingFile::open(dir.path(), limits).expect("open");
    for n in 0..20 {
        file.write_line(&format!("old line {n} with some padding"))
            .expect("write");
    }
    assert!(
        dir.path().join("haex.log.1").exists(),
        "the lines rotated into an archive"
    );

    file.clear().expect("clear");

    assert!(!all_text(dir.path()).contains("old line"));
    assert!(!dir.path().join("haex.log.1").exists());
    file.write_line("a new line").expect("write after clear");
    assert_eq!(
        fs::read_to_string(dir.path().join("haex.log")).expect("current"),
        "a new line\n"
    );
}

#[test]
fn a_sink_that_is_cleared_writes_the_next_line_to_a_fresh_file() {
    let dir = tempfile::tempdir().expect("dir");
    let sink = DiagnosticSink::new();
    sink.attach(dir.path(), LogLevel::Standard).expect("attach");
    sink.write_record(Level::Error, "haex_lib::test", "an old line");
    sink.flush_sync();
    assert!(all_text(dir.path()).contains("an old line"));

    // A line queued just before the call is written first and then goes with the rest.
    sink.write_record(
        Level::Error,
        "haex_lib::test",
        "a line queued before the clear",
    );
    assert!(sink.clear().expect("clear"));
    assert!(!all_text(dir.path()).contains("old line"));
    assert!(!all_text(dir.path()).contains("queued before"));

    sink.write_record(Level::Error, "haex_lib::test", "the first new line");
    sink.flush_sync();
    let text = all_text(dir.path());
    assert!(text.contains("the first new line"));
    assert_eq!(text.lines().count(), 1, "{text}");
}

#[test]
fn a_sink_without_a_log_leaves_the_folder_to_the_generic_path() {
    let sink = DiagnosticSink::new();
    assert!(!sink.clear().expect("clear"));
}
