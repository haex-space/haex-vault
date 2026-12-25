//! The envelope and the command bodies (contracts/protocol.md, tasks T004). What the parser
//! rejects is dropped and logged by the intake; what a command's body gets wrong is `malformed`.

use std::path::Path;

use serde_json::{json, Value};

use super::*;

fn sample() -> Envelope {
    Envelope::new(
        Some("6f1c0a52-9b0f-4a39-8e0e-1d2b3c4d5e6f"),
        7,
        MessageType::Answer,
        1_000,
        2_000,
        json!({"requestId": "r1", "text": "main"}),
    )
}

/// The envelope as a JSON object, to change one field of it.
fn as_object(envelope: &Envelope) -> serde_json::Map<String, Value> {
    match serde_json::from_slice(&envelope.to_bytes().expect("serialize")).expect("json") {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

fn parse_object(map: &serde_json::Map<String, Value>) -> Result<Envelope, ParseError> {
    Envelope::parse(&serde_json::to_vec(map).expect("serialise"))
}

fn contract() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../specs/114-remote-agent-host-core/contracts/protocol.md");
    std::fs::read_to_string(path).expect("read contracts/protocol.md")
}

/// The text between the backticks at the start of a table row: "| `start` | ..." gives "start".
fn first_cell_names(section: &str) -> Vec<String> {
    section
        .lines()
        .filter(|l| l.starts_with("| `"))
        .filter_map(|l| l.split('`').nth(1))
        .map(str::to_owned)
        .collect()
}

fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let start = text
        .find(heading)
        .unwrap_or_else(|| panic!("no section {heading}"));
    let rest = &text[start + heading.len()..];
    let end = rest.find("\n#").unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn every_field_survives_a_round_trip() {
    let envelope = sample();
    assert_eq!(
        Envelope::parse(&envelope.to_bytes().expect("serialize")),
        Ok(envelope)
    );
}

#[test]
fn the_control_stream_has_a_null_session() {
    let envelope = Envelope::new(None, 1, MessageType::List, 0, 10, json!({}));
    let back = Envelope::parse(&envelope.to_bytes().expect("serialize")).expect("parse");
    assert_eq!(back.session, None);
    assert!(as_object(&envelope)
        .get("session")
        .is_some_and(Value::is_null));
}

#[test]
fn what_is_not_json_is_rejected() {
    assert_eq!(Envelope::parse(b"not json"), Err(ParseError::NotJson));
    assert_eq!(Envelope::parse(b"[1,2]"), Err(ParseError::NotJson));
    assert_eq!(Envelope::parse(b""), Err(ParseError::NotJson));
}

#[test]
fn an_envelope_over_the_protocol_limit_is_rejected_before_parsing() {
    let mut bytes = sample().to_bytes().expect("serialize");
    bytes.resize(MAX_EVENT_BYTES + 1, b' ');
    assert_eq!(Envelope::parse(&bytes), Err(ParseError::TooLarge));
}

#[test]
fn serialization_refuses_an_oversized_envelope() {
    let oversized = Envelope::new(
        None,
        1,
        MessageType::Start,
        0,
        1,
        json!({
            "project": "p", "agent": "claude", "prompt": "x".repeat(MAX_EVENT_BYTES), "worktree": false
        }),
    );
    assert!(matches!(oversized.to_bytes(), Err(EncodeError::TooLarge)));
}

#[test]
fn another_version_is_rejected_before_anything_else_is_read() {
    let mut map = as_object(&sample());
    map.insert("v".into(), json!(2));
    assert_eq!(parse_object(&map), Err(ParseError::UnknownVersion));
    // Even when the rest of a future version has a shape this one cannot read.
    assert_eq!(
        Envelope::parse(br#"{"v":2,"x":1}"#),
        Err(ParseError::UnknownVersion)
    );
    map.remove("v");
    assert_eq!(parse_object(&map), Err(ParseError::UnknownVersion));
}

#[test]
fn a_missing_or_mistyped_field_is_rejected_and_names_the_field() {
    for (field, wrong) in [
        ("session", json!(7)),
        ("seq", json!("1")),
        ("seq", json!(0)),
        ("seq", json!(1.5)),
        ("type", json!(3)),
        ("nonce", json!(9)),
        ("issuedAt", json!("x")),
        ("expiresAt", json!(null)),
    ] {
        let mut map = as_object(&sample());
        map.insert(field.into(), wrong.clone());
        assert!(
            matches!(parse_object(&map), Err(ParseError::Invalid(f)) if f == field),
            "{field} = {wrong}"
        );
    }
    for field in [
        "session",
        "seq",
        "type",
        "nonce",
        "issuedAt",
        "expiresAt",
        "body",
    ] {
        let mut map = as_object(&sample());
        map.remove(field);
        assert!(
            matches!(parse_object(&map), Err(ParseError::Invalid(f)) if f == field),
            "missing {field}"
        );
    }
}

#[test]
fn a_nonce_is_128_bits_of_base64url_without_padding() {
    let nonce = Envelope::fresh_nonce();
    assert_eq!(nonce.len(), 22);
    let bytes = URL_SAFE_NO_PAD.decode(&nonce).expect("base64url");
    assert_eq!(bytes.len(), 16);
    assert_ne!(nonce, Envelope::fresh_nonce());

    for bad in [
        "",
        "short",
        "AAAAAAAAAAAAAAAAAAAAAA==",
        "AAAAAAAAAAAAAAAAAAAA+/",
        "AAAAAAAAAAAAAAAAAAAAAAAA",
    ] {
        let mut map = as_object(&sample());
        map.insert("nonce".into(), json!(bad));
        assert!(
            matches!(parse_object(&map), Err(ParseError::Invalid("nonce"))),
            "{bad:?}"
        );
    }
}

#[test]
fn an_unknown_type_parses_and_is_left_to_the_intake() {
    let mut map = as_object(&sample());
    map.insert("type".into(), json!("teleport"));
    let envelope = parse_object(&map).expect("parse");
    assert_eq!(envelope.message_type(), None);
}

#[test]
fn the_message_types_are_the_eighteen_of_the_contract_with_their_classes() {
    let names: Vec<_> = MessageType::ALL.iter().map(|t| t.as_str()).collect();
    assert_eq!(
        names,
        [
            "start",
            "list",
            "resultHistory",
            "answer",
            "instruction",
            "interrupt",
            "stop",
            "history",
            "output",
            "created",
            "state",
            "step",
            "request",
            "answered",
            "closed",
            "linked",
            "input",
            "result"
        ]
    );
    for t in MessageType::ALL {
        assert_eq!(MessageType::parse(t.as_str()), Some(t));
    }
    assert_eq!(MessageType::parse("Start"), None);
    let commands = MessageType::ALL
        .iter()
        .filter(|t| t.class() == Class::Command)
        .count();
    let events = MessageType::ALL
        .iter()
        .filter(|t| t.class() == Class::Event)
        .count();
    assert_eq!((commands, events), (9, 8));
    assert_eq!(MessageType::Result.class(), Class::Result);
}

#[test]
fn the_command_types_are_those_of_the_contracts_table() {
    let text = contract();
    let in_contract = first_cell_names(section(&text, "## Commands (controller to host)"));
    let in_code: Vec<_> = MessageType::ALL
        .iter()
        .filter(|t| t.class() == Class::Command)
        .map(|t| t.as_str().to_owned())
        .collect();
    assert_eq!(in_code, in_contract);
}

#[test]
fn the_reasons_are_those_of_the_contract_and_serialise_to_their_names() {
    let text = contract();
    let listed = section(&text, "### Reasons");
    let in_contract: Vec<String> = listed
        .split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect();
    let in_code: Vec<_> = Reason::ALL.iter().map(|r| r.as_str().to_owned()).collect();
    assert_eq!(in_code, in_contract);
    for reason in Reason::ALL {
        assert_eq!(
            serde_json::to_value(reason).expect("json"),
            json!(reason.as_str())
        );
    }
}

fn command(kind: MessageType, body: Value) -> Result<Command, Reason> {
    Command::parse(kind, &body)
}

#[test]
fn each_command_reads_its_body() {
    assert_eq!(
        command(
            MessageType::Start,
            json!({"project": "git:example.org/a/b", "agent": "claude", "prompt": "go", "worktree": true})
        ),
        Ok(Command::Start(StartBody {
            project: "git:example.org/a/b".into(),
            agent: "claude".into(),
            prompt: "go".into(),
            worktree: true
        }))
    );
    assert_eq!(
        command(MessageType::List, json!({"limit": 10})),
        Ok(Command::List(ListBody {
            after: None,
            limit: 10
        }))
    );
    assert_eq!(
        command(
            MessageType::List,
            json!({"after": "2026-01-01T00:00:00Z|id", "limit": 3})
        ),
        Ok(Command::List(ListBody {
            after: Some("2026-01-01T00:00:00Z|id".into()),
            limit: 3
        }))
    );
    assert_eq!(
        command(MessageType::ResultHistory, json!({"after": 8, "limit": 5})),
        Ok(Command::ResultHistory(ResultHistoryBody {
            after: 8,
            limit: 5
        }))
    );
    for (kind, body) in [
        (MessageType::List, json!({"limit": 0})),
        (MessageType::List, json!({"limit": 33})),
        (MessageType::ResultHistory, json!({"after": 8, "limit": 1})),
        (MessageType::ResultHistory, json!({"after": 8, "limit": 33})),
    ] {
        assert_eq!(command(kind, body), Err(Reason::Malformed));
    }
    assert_eq!(
        command(
            MessageType::Answer,
            json!({"requestId": "r1", "text": "yes"})
        ),
        Ok(Command::Answer(AnswerBody {
            request_id: "r1".into(),
            text: "yes".into()
        }))
    );
    assert_eq!(
        command(
            MessageType::Instruction,
            json!({"text": "continue", "basis": 7})
        ),
        Ok(Command::Instruction(InstructionBody {
            text: "continue".into(),
            basis: 7
        }))
    );
    assert_eq!(
        command(MessageType::Instruction, json!({"text": "continue"})),
        Err(Reason::Malformed),
        "an instruction names the last event its sender knew"
    );
    assert_eq!(
        command(MessageType::Interrupt, json!({})),
        Ok(Command::Interrupt)
    );
    assert_eq!(command(MessageType::Stop, json!({})), Ok(Command::Stop));
    assert_eq!(
        command(MessageType::History, json!({"after": 7, "limit": 50})),
        Ok(Command::History(HistoryBody {
            after: 7,
            limit: 50
        }))
    );
    assert_eq!(
        command(MessageType::Output, json!({"outputId": "o1"})),
        Ok(Command::Output(OutputBody {
            output_id: "o1".into(),
        }))
    );
}

#[test]
fn a_body_that_does_not_fit_its_command_is_malformed() {
    let start = json!({"project": "p", "agent": "claude", "prompt": "x", "worktree": false});
    for field in ["project", "agent", "prompt", "worktree"] {
        let mut body = start.clone();
        body.as_object_mut().expect("object").remove(field);
        assert_eq!(
            command(MessageType::Start, body),
            Err(Reason::Malformed),
            "{field}"
        );
    }
    assert_eq!(
        command(MessageType::Answer, json!({"requestId": 5, "text": "x"})),
        Err(Reason::Malformed)
    );
    assert_eq!(
        command(MessageType::History, json!({"after": -1, "limit": 5})),
        Err(Reason::Malformed)
    );
    assert_eq!(
        command(MessageType::Output, json!({"outputId": 7})),
        Err(Reason::Malformed)
    );
    for body in [json!(null), json!([]), json!("x"), json!(3)] {
        assert_eq!(
            command(MessageType::Stop, body.clone()),
            Err(Reason::Malformed),
            "{body}"
        );
    }
}

#[test]
fn a_type_that_is_no_command_is_malformed_as_a_command() {
    assert_eq!(
        command(MessageType::Step, json!({})),
        Err(Reason::Malformed)
    );
    assert_eq!(
        command(MessageType::Result, json!({})),
        Err(Reason::Malformed)
    );
}

#[test]
fn an_unnamed_non_path_field_is_ignored_and_never_reaches_the_command() {
    let parsed = command(
        MessageType::Start,
        json!({"project": "p", "agent": "claude", "prompt": "x", "worktree": true,
               "futureOption": "ignored"}),
    )
    .expect("a start with extra fields still reads");
    assert_eq!(
        parsed,
        Command::Start(StartBody {
            project: "p".into(),
            agent: "claude".into(),
            prompt: "x".into(),
            worktree: true
        })
    );
}

#[test]
fn a_start_path_or_command_line_field_has_its_specific_refusal_reason() {
    let valid = json!({"project": "p", "agent": "claude", "prompt": "x", "worktree": true});
    for field in [
        "path",
        "cwd",
        "workingDirectory",
        "projectPath",
        "projectDir",
        "command",
        "commandLine",
        "command_line",
        "cmd",
        "argv",
    ] {
        let mut body = valid.clone();
        body.as_object_mut()
            .expect("object")
            .insert(field.into(), json!("unsafe"));
        assert_eq!(
            command(MessageType::Start, body),
            Err(Reason::StartFieldNotAllowed),
            "{field}"
        );
    }
    // Reject the forbidden field even if another required field is absent.
    assert_eq!(
        command(MessageType::Start, json!({"path": "/tmp"})),
        Err(Reason::StartFieldNotAllowed)
    );
}

#[test]
fn the_validity_of_a_message_is_expiry_minus_issued_at() {
    let envelope = sample();
    assert_eq!(envelope.validity_ms(), 1_000);
}
