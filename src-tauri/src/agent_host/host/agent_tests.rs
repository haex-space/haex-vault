use std::collections::VecDeque;

use async_trait::async_trait;

use super::{parse_line, AgentDriver, Line, LineReader, Next, RequestKind};

struct Lines(VecDeque<String>);

#[async_trait]
impl AgentDriver for Lines {
    async fn next_line(&mut self) -> Option<String> {
        self.0.pop_front()
    }
}

fn reader(lines: &[&str]) -> LineReader {
    LineReader::new(Box::new(Lines(
        lines.iter().map(|l| (*l).to_owned()).collect(),
    )))
}

#[test]
fn each_line_of_the_format_parses_to_its_output() {
    assert_eq!(
        parse_line(r#"{"t":"text","text":"looking at the test"}"#),
        Line::Text {
            text: "looking at the test".into()
        }
    );
    assert_eq!(
        parse_line(r#"{"t":"toolCall","name":"read_file","input":"src/lib.rs"}"#),
        Line::ToolCall {
            name: "read_file".into(),
            input: "src/lib.rs".into()
        }
    );
    assert_eq!(
        parse_line(r#"{"t":"toolResult","name":"read_file","text":"fn main","bytes":9000}"#),
        Line::ToolResult {
            name: "read_file".into(),
            text: "fn main".into(),
            bytes: 9000
        }
    );
    assert_eq!(
        parse_line(
            r#"{"t":"question","request":"r1","kind":"approval","prompt":"Run it?","options":["yes","no"]}"#
        ),
        Line::Question {
            request: "r1".into(),
            kind: RequestKind::Approval,
            prompt: "Run it?".into(),
            options: vec!["yes".into(), "no".into()]
        }
    );
    assert_eq!(parse_line(r#"{"t":"finish"}"#), Line::Finish);
    assert_eq!(
        parse_line(r#"{"t":"copy","parentSession":"11111111-1111-4111-8111-111111111111"}"#),
        Line::Copy {
            parent_session: "11111111-1111-4111-8111-111111111111".into()
        }
    );
}

#[test]
fn what_the_person_did_at_the_machine_parses_to_its_lines() {
    assert_eq!(
        parse_line(r#"{"t":"answered","request":"r1"}"#),
        Line::Answered {
            request: "r1".into()
        }
    );
    assert_eq!(
        parse_line(r#"{"t":"input","text":"use the other branch"}"#),
        Line::Input {
            text: "use the other branch".into()
        }
    );
}

#[test]
fn a_question_without_options_has_none_and_a_tool_result_without_a_size_has_its_own_length() {
    assert_eq!(
        parse_line(r#"{"t":"question","request":"r1","kind":"question","prompt":"Which branch?"}"#),
        Line::Question {
            request: "r1".into(),
            kind: RequestKind::Question,
            prompt: "Which branch?".into(),
            options: Vec::new()
        }
    );
    assert_eq!(
        parse_line(r#"{"t":"toolResult","name":"n","text":"abc"}"#),
        Line::ToolResult {
            name: "n".into(),
            text: "abc".into(),
            bytes: 3
        }
    );
}

#[test]
fn a_line_that_does_not_parse_becomes_raw_and_keeps_its_text() {
    for line in [
        "plain output",
        "",
        "{not json",
        r#"{"t":"teleport"}"#,
        r#"{"t":"text"}"#,
        r#"{"t":"question","request":"r1","kind":"riddle","prompt":"?"}"#,
        r#"["t","text"]"#,
        r#"{"t":"answered"}"#,
        r#"{"t":"answered","request":7}"#,
        r#"{"t":"input"}"#,
    ] {
        assert_eq!(parse_line(line), Line::Raw(line.to_owned()), "{line:?}");
    }
}

#[tokio::test]
async fn the_reader_passes_lines_on_and_stops_at_finish() {
    let mut reader = reader(&[
        r#"{"t":"text","text":"a"}"#,
        "garbage",
        r#"{"t":"finish"}"#,
        r#"{"t":"text","text":"after"}"#,
    ]);
    assert_eq!(
        reader.next().await,
        Next::Line(Line::Text { text: "a".into() })
    );
    assert_eq!(reader.next().await, Next::Line(Line::Raw("garbage".into())));
    assert_eq!(reader.next().await, Next::Finished);
    assert_eq!(
        reader.next().await,
        Next::Finished,
        "finished stays finished"
    );
}

#[tokio::test]
async fn an_end_of_lines_without_finish_is_a_crash() {
    let mut reader = reader(&[r#"{"t":"text","text":"a"}"#]);
    assert!(matches!(reader.next().await, Next::Line(_)));
    assert_eq!(reader.next().await, Next::Crashed);
    assert_eq!(reader.next().await, Next::Crashed);
}

#[tokio::test]
async fn an_end_after_finish_is_not_a_crash() {
    let mut reader = reader(&[r#"{"t":"finish"}"#]);
    assert_eq!(reader.next().await, Next::Finished);
}
