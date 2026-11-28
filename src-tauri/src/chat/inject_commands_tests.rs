//! Spec 072 US9: the wire shape of the injection commands (contracts/ipc.md "Message queue").

use serde_json::json;

use super::{InjectMessageArgs, InjectMessageResult, InjectOutcome, WithdrawInjectionArgs};
use crate::chat::turn_slots::Injection;

#[test]
fn the_arguments_are_read_in_camel_case_and_attachments_default_to_none() {
    let key = "5d9b9f0e-1f3a-4f4e-9d3e-7d3f0a0b1c2d";
    let thread = "0a4d9c8e-6f35-4a5e-8c54-3a77dd0b6b11";
    let args: InjectMessageArgs = serde_json::from_value(json!({
        "threadId": thread,
        "text": "und noch eine Seite",
        "idempotencyKey": key,
    }))
    .expect("args");

    assert_eq!(args.text, "und noch eine Seite");
    assert!(args.attachments.is_empty());
    assert_eq!(args.idempotency_key.to_string(), key);
    assert_eq!(args.thread_id.to_string(), thread);

    let with_file: InjectMessageArgs = serde_json::from_value(json!({
        "threadId": thread,
        "text": "mit Datei",
        "attachments": [{ "path": "/tmp/a.txt" }],
        "idempotencyKey": key,
    }))
    .expect("args with a file");
    assert_eq!(with_file.attachments.len(), 1);
}

#[test]
fn the_outcome_is_named_as_the_contract_says() {
    let taken = serde_json::to_value(InjectMessageResult {
        outcome: InjectOutcome::TakenIn,
    })
    .unwrap();
    let none = serde_json::to_value(InjectMessageResult {
        outcome: InjectOutcome::NoRunningTurn,
    })
    .unwrap();

    assert_eq!(taken, json!({ "outcome": "takenIn" }));
    assert_eq!(none, json!({ "outcome": "noRunningTurn" }));
}

#[test]
fn the_host_answer_maps_to_the_two_outcomes() {
    assert_eq!(
        InjectOutcome::from(Injection::TakenIn),
        InjectOutcome::TakenIn
    );
    assert_eq!(
        InjectOutcome::from(Injection::NoRunningTurn),
        InjectOutcome::NoRunningTurn
    );
}

#[test]
fn a_withdrawal_names_only_the_key() {
    let args: WithdrawInjectionArgs = serde_json::from_value(json!({
        "idempotencyKey": "5d9b9f0e-1f3a-4f4e-9d3e-7d3f0a0b1c2d",
    }))
    .expect("args");
    assert_eq!(
        args.idempotency_key.to_string(),
        "5d9b9f0e-1f3a-4f4e-9d3e-7d3f0a0b1c2d"
    );
}
