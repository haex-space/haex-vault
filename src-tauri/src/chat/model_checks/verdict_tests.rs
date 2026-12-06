//! Tests for the verdicts of the checks (spec 113 FR-008, SC-001): recorded raw outputs are pushed
//! through the engine's own output parser, and the verdict reads what came out, with no model loaded.
//! A fixture holds its expected `# status [kind]` on its first line; `# synthetic` marks a text written
//! from the format contract and not recorded from a model.

use std::fs;
use std::path::PathBuf;

use serde_json::json;

use super::{tool_call, Verdict};
use crate::adapters::types::{StreamChunk, ToolCall};
use crate::chat::eval::runner::Answer;
use crate::chat::model_checks::requests::{tool, TOOL_NAME};
use crate::chat::model_checks::store::{FailureKind, Status};
use crate::llm::llamacpp::formats::detect;
use crate::llm::llamacpp::streaming::Streamer;

/// The chat template whose format reads the output of each fixture directory.
const TEMPLATES: [(&str, &str); 3] = [
    (
        "hermes",
        include_str!("../../llm/llamacpp/fixtures/qwen3.jinja"),
    ),
    (
        "qwen_xml",
        include_str!("../../llm/llamacpp/fixtures/qwen3_5.jinja"),
    ),
    (
        "gemma4",
        include_str!("../../llm/llamacpp/fixtures/gemma4.jinja"),
    ),
];

/// What the engine delivers for `raw` as a model wrote it: the text goes through the streamer in small
/// pieces, as the generation delivers it, and the chunks are folded the way `ask` folds them.
fn answer_of(format_dir: &str, raw: &str) -> Answer {
    let template = TEMPLATES
        .iter()
        .find(|(dir, _)| *dir == format_dir)
        .expect("a known fixture directory")
        .1;
    let mut streamer = Streamer::new(detect(template), vec![tool()], false);
    let mut chunks = Vec::new();
    let letters: Vec<char> = raw.chars().collect();
    for piece in letters.chunks(7) {
        chunks.extend(streamer.push(&piece.iter().collect::<String>()));
    }
    chunks.extend(streamer.finish().chunks);

    let mut answer = Answer {
        calls: Vec::new(),
        text: String::new(),
        completion_tokens: None,
        total_ms: 0,
    };
    for chunk in chunks {
        match chunk {
            StreamChunk::Delta { content, .. } => answer.text.push_str(&content),
            StreamChunk::ToolCalls(calls) => answer.calls.extend(calls),
            _ => {}
        }
    }
    answer
}

struct Fixture {
    file: String,
    format_dir: String,
    status: String,
    kind: Option<String>,
    body: String,
}

fn fixtures(prefix: &str) -> Vec<Fixture> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/chat/model_checks/fixtures");
    let mut found = Vec::new();
    for (dir, _) in TEMPLATES {
        let mut files: Vec<_> = fs::read_dir(root.join(dir))
            .expect("fixture directory")
            .map(|entry| entry.expect("entry").path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(prefix))
            })
            .collect();
        files.sort();
        for path in files {
            let text = fs::read_to_string(&path).expect("read fixture");
            let mut lines = text.lines().peekable();
            let mut headers = Vec::new();
            while let Some(line) = lines.next_if(|line| line.starts_with('#')) {
                headers.push(line.trim_start_matches('#').trim().to_owned());
            }
            let mut words = headers
                .first()
                .expect("a header line")
                .split_whitespace()
                .map(str::to_owned);
            found.push(Fixture {
                file: format!("{dir}/{}", path.file_name().unwrap().to_string_lossy()),
                format_dir: dir.to_owned(),
                status: words.next().expect("a status"),
                kind: words.next(),
                body: lines.collect::<Vec<_>>().join("\n"),
            });
        }
    }
    found
}

fn answer(text: &str, calls: Vec<ToolCall>) -> Answer {
    Answer {
        calls,
        text: text.to_owned(),
        completion_tokens: None,
        total_ms: 0,
    }
}

fn call(name: &str, input: serde_json::Value) -> ToolCall {
    ToolCall {
        id: "c0".to_owned(),
        name: name.to_owned(),
        input,
    }
}

#[test]
fn every_recorded_tool_output_gets_the_verdict_of_its_header() {
    let all = fixtures("tool_call_");
    assert_eq!(all.len(), 15, "the outputs of the three formats");

    for fixture in all {
        let verdict = tool_call(&answer_of(&fixture.format_dir, &fixture.body));

        assert_eq!(verdict.status.as_str(), fixture.status, "{}", fixture.file);
        assert_eq!(
            verdict
                .failure_kind
                .map(FailureKind::as_str)
                .map(str::to_owned),
            fixture.kind,
            "{}",
            fixture.file
        );
    }
}

#[test]
fn a_leak_names_the_marker_it_found_and_a_clean_call_names_none() {
    let leaked = fixtures("tool_call_leaked");
    assert_eq!(
        leaked.len(),
        6,
        "a call as text, unwrapped, or a closing tag alone"
    );
    for fixture in leaked {
        let verdict = tool_call(&answer_of(&fixture.format_dir, &fixture.body));
        let marker = verdict.marker.expect("a marker");
        assert!(
            fixture.body.contains(marker),
            "{}: the marker is part of what the model wrote",
            fixture.file
        );
    }
    for fixture in fixtures("tool_call_clean") {
        let verdict = tool_call(&answer_of(&fixture.format_dir, &fixture.body));
        assert_eq!(verdict.marker, None, "{}", fixture.file);
    }
}

#[test]
fn markup_in_the_answer_decides_before_the_call_is_looked_at() {
    // The call itself is fine; the text next to it holds a leftover.
    let verdict = tool_call(&answer(
        "<tool_call>",
        vec![call(TOOL_NAME, json!({"city": "Paris"}))],
    ));
    assert_eq!(verdict.failure_kind, Some(FailureKind::LeakedToolCall));
    assert_eq!(verdict.marker, Some("<tool_call>"));

    let verdict = tool_call(&answer(
        "<think>hm",
        vec![call(TOOL_NAME, json!({"city": "Paris"}))],
    ));
    assert_eq!(verdict.failure_kind, Some(FailureKind::LeakedThinking));
}

#[test]
fn without_markup_the_call_decides() {
    let ok = json!({"city": "Paris"});
    assert_eq!(
        tool_call(&answer("", vec![])).failure_kind,
        Some(FailureKind::NoCall)
    );
    assert_eq!(
        tool_call(&answer("Sure.", vec![call("get_forecast", ok.clone())])).failure_kind,
        Some(FailureKind::CallNotValid),
        "another tool"
    );
    assert_eq!(
        tool_call(&answer("", vec![call(TOOL_NAME, json!({"city": 5}))])).failure_kind,
        Some(FailureKind::CallNotValid),
        "an input the schema rejects"
    );
    let passed = tool_call(&answer("Sure.", vec![call(TOOL_NAME, ok)]));
    assert_eq!(
        passed,
        Verdict {
            status: Status::Passed,
            failure_kind: None,
            marker: None
        }
    );
}
