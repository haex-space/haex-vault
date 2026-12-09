//! What the intake records in the command log and in its transaction for each command.

use super::*;

#[test]
fn every_parseable_command_leaves_a_log_row_whatever_became_of_it() {
    let rig = rig();
    rig.send(&rig.envelope(MessageType::Stop, json!({})));
    rig.send(&rig.envelope(MessageType::Start, json!({"project": 1})));
    let log = rig.store.command_log().expect("log");
    let rows: Vec<_> = log
        .iter()
        .map(|r| (r.kind.as_str(), r.outcome.as_str()))
        .collect();
    assert_eq!(rows, vec![("stop", "accepted"), ("start", "refused")]);
    assert_eq!(log[1].reason.as_deref(), Some("malformed"));
    assert_eq!(log[0].session_id.as_deref(), Some(SESSION));
}

#[test]
fn the_nonce_and_the_effect_of_a_command_are_recorded_in_one_transaction() {
    let stub = Arc::new(Stub {
        calls: AtomicUsize::new(0),
        reply: || Reply::Accepted(None),
        fail_first: true,
    });
    let rig = rig_with(stub, HostConfig::new(3).accept_controller(controller()));
    let command = rig.envelope(MessageType::Stop, json!({}));
    let sealed = rig.seal_from(&rig.controller_seal, &command);

    // The handler wrote its effect and then failed: nothing stands, not even the nonce or a result.
    assert!(rig.intake.receive(&sealed).is_err());
    assert_eq!(rig.store.latest_seq(SESSION).expect("latest"), 0);
    assert!(rig.store.command_log().expect("log").is_empty());
    assert!(rig
        .store
        .outbox_due(i64::MAX, 10)
        .expect("outbox")
        .is_empty());

    // So the same command can be received again, and then it runs.
    assert!(matches!(
        rig.intake.receive(&sealed).expect("retry"),
        Received::Answered {
            outcome: Outcome::Accepted,
            ..
        }
    ));
    assert_eq!(rig.store.latest_seq(SESSION).expect("latest"), 1);
}
