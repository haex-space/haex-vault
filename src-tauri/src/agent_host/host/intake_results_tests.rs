//! How a command is answered with a result sealed to its sender and how the handler's data and refusals reach it.

use super::*;

#[test]
fn a_command_is_answered_with_a_result_sealed_to_its_sender() {
    let rig = rig();
    let command = rig.envelope(MessageType::Stop, json!({}));
    assert_eq!(
        rig.send(&command),
        Received::Answered {
            result_seq: 1,
            outcome: Outcome::Accepted,
            reason: None
        }
    );
    let results = rig.results_for(&controller());
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].message_type(), Some(MessageType::Result));
    assert_eq!(
        results[0].session, None,
        "a result is on the control stream"
    );
    assert_eq!(results[0].seq, 1);
    assert_eq!(
        results[0].body,
        json!({"of": command.nonce, "outcome": "accepted"})
    );
    assert_eq!(rig.last_log(), ("stop".into(), "accepted".into(), None));
}

#[test]
fn the_data_of_the_handler_is_the_data_of_the_result() {
    let rig = rig_with(
        Stub::answering(|| Reply::Accepted(Some(json!({"session": SESSION})))),
        HostConfig::new(3).accept_controller(controller()),
    );
    rig.send(&rig.envelope(MessageType::Stop, json!({})));
    assert_eq!(
        rig.results_for(&controller())[0].body["data"],
        json!({"session": SESSION})
    );
}

#[test]
fn a_refusal_of_the_handler_is_the_reason_of_the_result() {
    let rig = rig_with(
        Stub::answering(|| Reply::Refused(Reason::UnknownSession)),
        HostConfig::new(3).accept_controller(controller()),
    );
    assert_eq!(
        rig.send(&rig.envelope(MessageType::Stop, json!({}))),
        refused(Reason::UnknownSession, 1)
    );
    assert_eq!(
        rig.results_for(&controller())[0].body["reason"],
        json!("unknownSession")
    );
    assert_eq!(rig.last_log().1, "refused");
}

#[test]
fn results_are_numbered_in_the_stream_of_each_recipient() {
    let rig = rig_with(
        Stub::answering(|| Reply::Accepted(None)),
        HostConfig::new(3)
            .accept_controller(controller())
            .accept_controller(stranger()),
    );
    let other = TestSeal::new(stranger());
    for _ in 0..2 {
        rig.send(&rig.envelope(MessageType::Stop, json!({})));
    }
    let sealed = rig.seal_from(&other, &rig.envelope(MessageType::Stop, json!({})));
    rig.intake.receive(&sealed).expect("receive");

    let seqs = |key: &PeerKey| {
        rig.results_for(key)
            .iter()
            .map(|e| e.seq)
            .collect::<Vec<_>>()
    };
    assert_eq!(seqs(&controller()), vec![1, 2]);
    assert_eq!(seqs(&stranger()), vec![1]);
}

#[test]
fn a_command_that_parses_to_its_typed_body_reaches_the_handler() {
    struct Check;
    impl Handler for Check {
        fn handle(&self, _tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError> {
            assert!(matches!(call.command, Command::Stop));
            assert_eq!(call.sender, controller());
            assert_eq!(call.session, Some(SESSION));
            assert_eq!(call.now_ms, START);
            Ok(Reply::Accepted(None))
        }
    }
    let mut rig = rig();
    rig.intake.register(MessageType::Stop, Arc::new(Check));
    assert!(matches!(
        rig.send(&rig.envelope(MessageType::Stop, json!({}))),
        Received::Answered {
            outcome: Outcome::Accepted,
            ..
        }
    ));
}
