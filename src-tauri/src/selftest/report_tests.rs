//! Tests of the report (spec 111 T029, contracts/report-schema.md version 1).

use jiff::tz::TimeZone;
use jiff::Timestamp;
use log::Level;
use serde_json::Value;

use crate::diagnostic_log::sink::format_record;

use super::report::{build, log_lines, to_json, to_text, DroppedRows, Environment, Report};
use super::runner::Summary;
use super::store::{ResultRow, RunRow};

fn environment() -> Environment {
    Environment {
        os: "linux".to_owned(),
        os_version: "6.2".to_owned(),
        arch: "x86_64".to_owned(),
        web_view: "WebKitGTK".to_owned(),
        web_view_version: "2.44".to_owned(),
        app_version: "3.2.1".to_owned(),
        device_model: None,
        memory_bytes: 16 * 1024 * 1024 * 1024,
        free_bytes: 100 * 1024 * 1024 * 1024,
        reference_device: false,
    }
}

fn run(state: &str, environment_json: Option<String>) -> RunRow {
    let summary = Summary {
        passed: 1,
        failed: 1,
        skipped: 0,
        not_applicable: 1,
        measurements: 1,
        note: None,
        dropped: None,
    };
    RunRow {
        run_id: "r1".to_owned(),
        started_at_ms: 1_700_000_000_000,
        ended_at_ms: Some(1_700_000_005_000),
        state: state.to_owned(),
        vault_kind: "custom".to_owned(),
        summary_json: Some(serde_json::to_string(&summary).expect("summary")),
        environment_json,
        report_file: None,
    }
}

fn row(seq: i64, outcome: &str) -> ResultRow {
    ResultRow {
        seq,
        suite: "files".to_owned(),
        check_id: format!("files.c{seq}"),
        name: format!("Check {seq}"),
        outcome: outcome.to_owned(),
        duration_ms: 12,
        detail: None,
        tried: None,
        value: None,
        unit: None,
        target: None,
        judged: false,
        source: "app".to_owned(),
    }
}

fn results() -> Vec<ResultRow> {
    let mut failed = row(2, "failed");
    failed.tried = Some("read at offset 4096".to_owned());
    failed.detail = Some("the bytes differ".to_owned());
    let mut measured = row(4, "measurement");
    measured.value = Some(12.5);
    measured.unit = Some("MiB".to_owned());
    measured.target = Some(64.0);
    measured.judged = true;
    vec![row(1, "passed"), failed, row(3, "not_applicable"), measured]
}

fn report() -> Report {
    let stored = serde_json::to_string(&environment()).expect("environment");
    build(
        &run("done", Some(stored)),
        &results(),
        &environment(),
        vec!["a log line".to_owned()],
    )
    .expect("a report")
}

#[test]
fn the_json_has_the_fields_of_version_1_and_no_others() {
    let json: Value = serde_json::from_str(&to_json(&report()).expect("json")).expect("parse");
    let object = json.as_object().expect("an object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "droppedRows",
            "endedAt",
            "environment",
            "logLines",
            "results",
            "runId",
            "schema",
            "startedAt",
            "state",
            "summary",
            "vaultKind",
        ]
    );
    assert_eq!(json["schema"], 1);
    assert_eq!(json["startedAt"], "2023-11-14T22:13:20Z");
    assert_eq!(json["endedAt"], "2023-11-14T22:13:25Z");
    assert_eq!(json["summary"]["notApplicable"], 1);
    let environment = json["environment"].as_object().expect("environment");
    let mut keys: Vec<&str> = environment.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "appVersion",
            "arch",
            "deviceModel",
            "freeBytes",
            "memoryBytes",
            "os",
            "osVersion",
            "referenceDevice",
            "webView",
            "webViewVersion",
        ]
    );
    assert_eq!(json["environment"]["deviceModel"], Value::Null);
}

#[test]
fn each_result_holds_name_suite_outcome_duration_and_what_was_tried_and_seen() {
    let json: Value = serde_json::from_str(&to_json(&report()).expect("json")).expect("parse");
    let results = json["results"].as_array().expect("results");
    assert_eq!(results.len(), 4);
    let failed = &results[1];
    assert_eq!(failed["checkId"], "files.c2");
    assert_eq!(failed["suite"], "files");
    assert_eq!(failed["name"], "Check 2");
    assert_eq!(failed["outcome"], "failed");
    assert_eq!(failed["durationMs"], 12);
    assert_eq!(failed["tried"], "read at offset 4096");
    assert_eq!(failed["detail"], "the bytes differ");
    assert_eq!(failed["source"], "app");
    assert_eq!(results[2]["outcome"], "notApplicable");
    let measured = &results[3];
    assert_eq!(measured["outcome"], "measurement");
    assert_eq!(
        (&measured["value"], &measured["unit"], &measured["target"]),
        (&Value::from(12.5), &Value::from("MiB"), &Value::from(64.0))
    );
    assert_eq!(measured["judged"], true);
    assert_eq!(
        results[0]["judged"],
        Value::Null,
        "only a measurement is judged or not"
    );
}

#[test]
fn the_text_lists_the_environment_then_the_failed_checks_then_the_rest() {
    let text = to_text(&report());
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle} in\n{text}"))
    };
    let (environment, failed, rest) = (at("linux"), at("Check 2"), at("Check 1"));
    assert!(environment < failed && failed < rest, "{text}");
    assert!(text.contains("read at offset 4096") && text.contains("the bytes differ"));
    assert!(
        text.contains("12.5 MiB") && text.contains("64"),
        "the measurement shows value and target\n{text}"
    );
    assert!(text.contains("a log line"));
}

#[test]
fn a_run_without_a_stored_environment_takes_the_one_given() {
    let report = build(&run("interrupted", None), &[], &environment(), Vec::new()).expect("report");
    assert_eq!(report.environment, environment());
    assert_eq!(report.state, "interrupted");
}

#[test]
fn a_run_that_never_ended_has_no_report_yet() {
    let mut running = run("running", None);
    running.ended_at_ms = None;
    assert!(build(&running, &[], &environment(), Vec::new()).is_err());
}

#[test]
fn every_report_holds_the_environment_and_the_log_lines() {
    // SC-007: a report is useful without asking the person anything more.
    for state in ["done", "stopped", "interrupted"] {
        let report = build(
            &run(state, None),
            &[],
            &environment(),
            vec!["line".to_owned()],
        )
        .expect("report");
        let json: Value = serde_json::from_str(&to_json(&report).expect("json")).expect("parse");
        assert!(json["environment"]["os"].is_string(), "{state}");
        assert_eq!(json["logLines"][0], "line", "{state}");
    }
}

fn write_log(folder: &std::path::Path, lines: &[&str]) {
    std::fs::write(folder.join("haex.log"), lines.join("\n") + "\n").expect("log");
}

#[test]
fn the_log_lines_of_a_run_are_those_of_its_window_and_those_that_carry_its_id() {
    let dir = tempfile::tempdir().expect("dir");
    // The reader turns the local time of a line back into milliseconds, so the lines are written
    // from the same instants.
    let line = |ms: i64, level: Level, origin: &str, message: &str| {
        let at = Timestamp::from_millisecond(ms)
            .expect("a time")
            .to_zoned(TimeZone::system())
            .datetime();
        format_record(at, level, origin, message)
    };
    let before = line(1_699_999_990_000, Level::Info, "app", "before the run");
    let inside = line(
        1_700_000_002_000,
        Level::Info,
        "selftest",
        "selftest[run=r1] a step",
    );
    let other = line(
        1_700_000_003_000,
        Level::Warn,
        "sync",
        "a line of the window",
    );
    let after = line(1_700_000_020_000, Level::Info, "app", "after the run");
    write_log(dir.path(), &[&before, &inside, &other, &after]);

    let lines = log_lines(dir.path(), "r1", 1_700_000_000_000, 1_700_000_005_000).expect("lines");
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("a step") && lines[1].contains("a line of the window"));
}

#[test]
fn a_folder_without_a_log_gives_no_lines() {
    let dir = tempfile::tempdir().expect("dir");
    assert!(log_lines(dir.path(), "r1", 0, i64::MAX)
        .expect("lines")
        .is_empty());
}

#[test]
fn the_report_shows_the_dropped_rows_and_keeps_them_out_of_the_summary() {
    let summary = Summary {
        passed: 1,
        dropped: Some(vec![DroppedRows {
            source: "ext-1".to_owned(),
            count: 3,
            reason: "text too long".to_owned(),
        }]),
        ..Summary::default()
    };
    let mut stored = run("done", None);
    stored.summary_json = Some(serde_json::to_string(&summary).expect("summary"));

    let report = build(&stored, &[], &environment(), Vec::new()).expect("report");

    assert_eq!(report.dropped_rows.len(), 1);
    assert_eq!(report.dropped_rows[0].source, "ext-1");
    assert_eq!(report.dropped_rows[0].count, 3);
    assert_eq!(report.summary.dropped, None);
    assert_eq!(report.summary.passed, 1);
    assert!(to_text(&report).contains("Dropped rows\n  3 from ext-1: text too long\n"));
}
