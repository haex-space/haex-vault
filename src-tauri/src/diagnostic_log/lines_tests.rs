//! Tests of the log parser (spec 117 T005, research R5): every record the sink writes reads back to
//! the same time, level, origin and message, and its key survives a rotation and a compaction.

use std::fs;

use jiff::civil::{date, DateTime};
use jiff::tz::TimeZone;
use log::Level;

use super::*;
use crate::diagnostic_log::rotation::{Limits, RotatingFile};
use crate::diagnostic_log::sink::{format_record, MAX_RECORD};

fn ms(at: DateTime) -> i64 {
    at.to_zoned(TimeZone::system())
        .expect("a local time")
        .timestamp()
        .as_millisecond()
}

fn one(text: &str) -> LogRecord {
    let mut records = parse(text);
    assert_eq!(
        records.len(),
        1,
        "one record expected in {text:?}, got {records:?}"
    );
    records.remove(0)
}

fn assert_round_trip(at: DateTime, level: Level, origin: &str, message: &str) {
    let line = format_record(at, level, origin, message);
    let record = one(&format!("{line}\n"));
    assert_eq!(record.at_ms, ms(at), "time of {line:?}");
    assert_eq!(record.level, level.as_str(), "level of {line:?}");
    assert_eq!(record.origin, origin, "origin of {line:?}");
    let expected = message.replace("\r\n", "\n").replace('\r', "\n");
    if expected.len() + 64 < MAX_RECORD {
        assert_eq!(record.message, expected, "message of {line:?}");
    } else {
        assert!(
            record.message.ends_with("…[cut]"),
            "cut mark kept: {:?}",
            &record.message[record.message.len().saturating_sub(40)..]
        );
        let kept = record.message.trim_end_matches(" …[cut]");
        assert!(
            expected.starts_with(kept),
            "the cut message is a prefix of the original"
        );
    }
}

#[test]
fn every_kind_of_record_the_sink_writes_reads_back() {
    let at = date(2026, 11, 21).at(7, 2, 2, 123_000_000);
    for level in [
        Level::Error,
        Level::Warn,
        Level::Info,
        Level::Debug,
        Level::Trace,
    ] {
        assert_round_trip(at, level, "ui", "boom");
    }
    assert_round_trip(
        at,
        Level::Warn,
        "haex_lib::sync::engine",
        "with :: in the origin",
    );
    assert_round_trip(at, Level::Error, "ui", "TypeError: x\nat a\r\nat b");
    assert_round_trip(
        at,
        Level::Error,
        "ui",
        "    indented\n\n    and empty lines\n",
    );
    assert_round_trip(at, Level::Info, "ui", "");
    assert_round_trip(
        at,
        Level::Info,
        "ui",
        "a line that looks like a record:\n[2026-11-21][07:02:02.123][ERROR][ui] x",
    );
    assert_round_trip(at, Level::Warn, "ui", &"x\n".repeat(MAX_RECORD / 2));
    assert_round_trip(at, Level::Warn, "ui", &"ü".repeat(MAX_RECORD));
}

#[test]
fn records_of_a_text_come_in_their_order_with_their_stacks() {
    let first = date(2026, 11, 21).at(7, 2, 2, 0);
    let second = date(2026, 11, 21).at(7, 2, 3, 500_000_000);
    let text = format!(
        "{}\n{}\n",
        format_record(first, Level::Error, "ui", "TypeError\nat a\nat b"),
        format_record(second, Level::Info, "haex_lib::x", "fine"),
    );
    let records = parse(&text);
    let seen: Vec<(&str, &str)> = records
        .iter()
        .map(|r| (r.level.as_str(), r.message.as_str()))
        .collect();
    assert_eq!(seen, [("ERROR", "TypeError\nat a\nat b"), ("INFO", "fine")]);
    assert_eq!(records[1].at_ms - records[0].at_ms, 1_500);
}

#[test]
fn a_line_that_cannot_be_parsed_continues_the_record_before_it() {
    let at = date(2026, 11, 21).at(7, 2, 2, 0);
    let text = format!(
        "{}\nnot a record line\n",
        format_record(at, Level::Warn, "ui", "first")
    );
    let record = one(&text);
    assert_eq!(record.message, "first\nnot a record line");
}

#[test]
fn a_line_that_cannot_be_parsed_first_in_a_file_is_a_record_of_its_own() {
    let at = date(2026, 11, 21).at(7, 2, 2, 0);
    let text = format!(
        "garbage from a damaged file\n{}\n",
        format_record(at, Level::Warn, "ui", "next")
    );
    let records = parse(&text);
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(records[0].level, "INFO");
    assert_eq!(records[0].origin, "?");
    assert_eq!(records[0].message, "garbage from a damaged file");
    assert_eq!(
        records[0].at_ms,
        ms(at),
        "takes the time of the record after it"
    );
    assert_eq!(records[1].message, "next");
}

#[test]
fn equal_records_of_the_same_millisecond_get_different_keys() {
    let at = date(2026, 11, 21).at(7, 2, 2, 0);
    let line = format_record(at, Level::Warn, "ui", "twice");
    let records = parse(&format!("{line}\n{line}\n"));
    assert_eq!(records.len(), 2);
    assert_ne!(records[0].key, records[1].key, "{records:?}");
    let other = parse(&format!(
        "{}\n",
        format_record(at, Level::Warn, "ui", "other")
    ));
    assert_ne!(records[0].key, other[0].key);
}

fn numbered(number: usize) -> String {
    let at = date(2026, 11, 21).at(7, 0, 0, 0) + jiff::Span::new().milliseconds(number as i64);
    format_record(
        at,
        Level::Info,
        "test",
        &format!("record {number:03} {}", "x".repeat(40)),
    )
}

fn keys_by_message(folder: &std::path::Path) -> Vec<(String, String)> {
    read_folder(folder)
        .expect("read the log folder")
        .into_iter()
        .map(|r| (r.message, r.key))
        .collect()
}

#[test]
fn files_are_read_oldest_first_and_keys_survive_a_rotation() {
    let dir = tempfile::tempdir().unwrap();
    let limits = Limits {
        files: 4,
        bytes: 300,
    };
    let mut log = RotatingFile::open(dir.path(), limits).unwrap();
    log.write_line(&numbered(1)).unwrap();
    log.write_line(&numbered(2)).unwrap();
    log.flush().unwrap();
    let before = keys_by_message(dir.path());
    assert_eq!(before.len(), 2);

    for number in 3..=6 {
        log.write_line(&numbered(number)).unwrap();
    }
    log.flush().unwrap();
    assert!(
        dir.path().join("haex.log.1").exists(),
        "the log rotated: {:?}",
        fs::read_dir(dir.path()).unwrap().count()
    );
    let after = keys_by_message(dir.path());
    let messages: Vec<&str> = after.iter().map(|(m, _)| &m[..10]).collect();
    assert_eq!(
        messages,
        [
            "record 001",
            "record 002",
            "record 003",
            "record 004",
            "record 005",
            "record 006"
        ],
        "oldest first across files"
    );
    assert_eq!(
        &after[..2],
        &before[..],
        "keys before and after the rotation"
    );
}

#[test]
fn keys_survive_a_compaction() {
    let dir = tempfile::tempdir().unwrap();
    let mut log = RotatingFile::open(
        dir.path(),
        Limits {
            files: 4,
            bytes: 300,
        },
    )
    .unwrap();
    for number in 1..=6 {
        log.write_line(&numbered(number)).unwrap();
    }
    log.flush().unwrap();
    let before = keys_by_message(dir.path());

    log.set_limits(Limits {
        files: 1,
        bytes: 300,
    })
    .unwrap();
    log.flush().unwrap();
    let after = keys_by_message(dir.path());
    assert!(
        after.len() < before.len(),
        "the compaction dropped old records: {after:?}"
    );
    for kept in &after {
        assert!(
            before.contains(kept),
            "{kept:?} changed its key in the compaction"
        );
    }
}

#[test]
fn a_missing_folder_reads_as_no_records() {
    let dir = tempfile::tempdir().unwrap();
    let records = read_folder(&dir.path().join("logs")).expect("a missing folder is no error");
    assert!(records.is_empty());
}

#[test]
fn a_folder_that_cannot_be_listed_is_an_error_not_an_empty_log() {
    let dir = tempfile::tempdir().unwrap();
    let not_a_folder = dir.path().join("haex.log");
    fs::write(&not_a_folder, "[2026-11-21][07:02:02.123][WARN][ui] x\n").unwrap();
    let result = read_folder(&not_a_folder);
    assert!(
        result.is_err(),
        "a path that is no folder read as {result:?}, which hides the failure"
    );
}
