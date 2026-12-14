//! Which incoming messages are dropped, ignored or refused and why.

use super::*;

#[test]
fn a_message_whose_seal_does_not_open_is_dropped_without_a_result() {
    let rig = rig();
    let mut sealed = rig.seal_from(
        &rig.controller_seal,
        &rig.envelope(MessageType::Stop, json!({})),
    );
    let last = sealed.len() - 1;
    sealed[last] ^= 1;
    assert_eq!(
        rig.intake.receive(&sealed).expect("receive"),
        Received::Dropped(Dropped::Seal)
    );
    assert_eq!(rig.stop.calls(), 0);
    assert!(rig
        .store
        .outbox_due(i64::MAX, 10)
        .expect("outbox")
        .is_empty());
}

#[test]
fn an_envelope_that_does_not_parse_or_has_an_unknown_version_is_dropped_without_a_result() {
    let rig = rig();
    let garbage = rig
        .controller_seal
        .seal(&host_key(), b"not json", START)
        .expect("seal");
    assert_eq!(
        rig.intake.receive(&garbage).expect("receive"),
        Received::Dropped(Dropped::Parse(ParseError::NotJson))
    );
    let mut value =
        serde_json::to_value(rig.envelope(MessageType::Stop, json!({}))).expect("value");
    value["v"] = json!(2);
    let future = rig
        .controller_seal
        .seal(&host_key(), value.to_string().as_bytes(), START)
        .expect("seal");
    assert_eq!(
        rig.intake.receive(&future).expect("receive"),
        Received::Dropped(Dropped::Parse(ParseError::UnknownVersion))
    );
    assert!(rig
        .store
        .outbox_due(i64::MAX, 10)
        .expect("outbox")
        .is_empty());
    assert_eq!(rig.stop.calls(), 0);
}

#[test]
fn a_message_of_an_unknown_type_or_an_event_is_logged_and_ignored() {
    let rig = rig();
    let mut unknown = rig.envelope(MessageType::Stop, json!({}));
    unknown.kind = "teleport".into();
    assert_eq!(rig.send(&unknown), Received::Ignored);
    assert_eq!(rig.last_log(), ("teleport".into(), "ignored".into(), None));

    assert_eq!(
        rig.send(&rig.envelope(MessageType::Step, json!({}))),
        Received::Ignored,
        "an event is no command"
    );
    assert!(
        rig.store
            .outbox_due(i64::MAX, 10)
            .expect("outbox")
            .is_empty(),
        "no result"
    );
    // It is not fatal: the next command is answered.
    assert!(matches!(
        rig.send(&rig.envelope(MessageType::Stop, json!({}))),
        Received::Answered { .. }
    ));
}

#[test]
fn a_sender_that_is_not_on_the_list_is_refused_and_counted() {
    let rig = rig();
    let outsider = TestSeal::new(stranger());
    let sealed = rig.seal_from(&outsider, &rig.envelope(MessageType::Stop, json!({})));
    assert_eq!(
        rig.intake.receive(&sealed).expect("receive"),
        refused(Reason::NotAllowed, 1)
    );
    assert_eq!(rig.stop.calls(), 0);
    assert!(rig.store.command_log().expect("log").is_empty());
    let row = crate::agent_host::host::unlisted::rows(&rig.store)
        .expect("rows")
        .pop()
        .expect("row");
    assert_eq!(
        (row.sender, row.last_type.as_str(), row.count),
        (Some(stranger()), "stop", 1)
    );
}

#[test]
fn a_supported_command_with_a_body_that_does_not_fit_is_malformed() {
    let rig = rig();
    assert_eq!(
        rig.send(&rig.envelope(MessageType::Start, json!({"project": 1}))),
        refused(Reason::Malformed, 1)
    );
    assert_eq!(
        rig.send(&rig.envelope(
            MessageType::Start,
            json!({"project": "p", "agent": "a", "prompt": "x", "worktree": false, "cwd": "/etc"})
        )),
        refused(Reason::StartFieldNotAllowed, 2)
    );
    assert_eq!(rig.stop.calls(), 0);
}

#[test]
fn a_command_without_a_handler_is_malformed() {
    let rig = rig();
    assert_eq!(
        rig.send(&rig.envelope(MessageType::Interrupt, json!({}))),
        refused(Reason::Malformed, 1)
    );
}
