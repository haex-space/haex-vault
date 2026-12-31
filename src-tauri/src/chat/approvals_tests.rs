//! A waiting tool call stands in the consent register (spec 126 T020). The register is one per
//! process, so every test looks for its own id.

use std::sync::Arc;

use uuid::Uuid;

use super::{facts, open, Withdraws};
use crate::adapters::cli_delegate::PendingToolApprovals;
use crate::chat::tools::{ApprovalDecision, RiskClass};
use crate::consent::{self, Asker, ConsentKind, Decided, Effect, OpenQuestion};
use crate::locks::lock_or_recover;

fn question(id: Uuid) -> Option<OpenQuestion> {
    let id = id.to_string();
    consent::register()
        .questions()
        .into_iter()
        .find(|open| open.id == id)
}

fn waiting(pending: &PendingToolApprovals, id: Uuid) -> bool {
    lock_or_recover(pending).contains_key(&id)
}

#[test]
fn a_waiting_call_is_a_question_about_its_tool() {
    let pending = PendingToolApprovals::default();
    let (id, thread) = (Uuid::new_v4(), Uuid::new_v4());
    let _receiver = open(
        &pending,
        id,
        facts(thread, "shell", RiskClass::Risky, false),
    );

    let open = question(id).expect("the question is open");
    assert_eq!(open.facts.kind, ConsentKind::ToolCall);
    assert_eq!(open.facts.asker, Asker::Conversation(thread));
    assert_eq!(open.facts.action.as_deref(), Some("shell"));
    assert_eq!(open.facts.effect, Effect::ForGood);
}

#[test]
fn a_write_to_the_memory_has_its_own_kind() {
    let asked = facts(Uuid::new_v4(), "memory_write", RiskClass::Safe, true);

    assert_eq!(asked.kind, ConsentKind::MemoryWrite);
    assert_eq!(asked.effect, Effect::Reversible);
}

#[tokio::test]
async fn a_decision_of_the_register_reaches_the_call() {
    for (yes, expected) in [
        (true, ApprovalDecision::Allow),
        (false, ApprovalDecision::Deny),
    ] {
        let pending = PendingToolApprovals::default();
        let id = Uuid::new_v4();
        let asked = facts(Uuid::new_v4(), "shell", RiskClass::Risky, false);
        let receiver = open(&pending, id, asked);

        assert_eq!(
            consent::register().decide(&id.to_string(), yes),
            Decided::Taken
        );

        assert_eq!(receiver.await, Ok(expected));
        assert!(!waiting(&pending, id));
        assert!(question(id).is_none());
    }
}

#[tokio::test]
async fn the_question_closes_with_the_call() {
    let pending = PendingToolApprovals::default();
    let id = Uuid::new_v4();
    let asked = facts(Uuid::new_v4(), "shell", RiskClass::Risky, false);
    let receiver = open(&pending, id, asked);

    // As stopping a turn or closing the vault does.
    lock_or_recover(&pending).clear();

    assert!(question(id).is_none());
    assert!(receiver.await.is_err());
    assert_eq!(
        consent::register().decide(&id.to_string(), true),
        Decided::TooLate
    );
}

#[test]
fn an_open_question_does_not_keep_the_calls_alive() {
    let pending = PendingToolApprovals::default();
    let id = Uuid::new_v4();
    let asked = facts(Uuid::new_v4(), "shell", RiskClass::Risky, false);
    let _receiver = open(&pending, id, asked);
    let calls = Arc::downgrade(&pending);

    drop(pending);

    assert!(calls.upgrade().is_none());
    assert!(question(id).is_none());
}

#[test]
fn a_call_that_gives_up_takes_its_question_along() {
    let pending = PendingToolApprovals::default();
    let id = Uuid::new_v4();
    let asked = facts(Uuid::new_v4(), "shell", RiskClass::Risky, false);
    let _receiver = open(&pending, id, asked);

    drop(Withdraws(&pending, id));

    assert!(question(id).is_none());
    assert!(waiting(&pending, id), "a late click is still a late one");
}
