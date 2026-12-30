//! The actions about knowledge that disagrees, and an intake with a model, against a real vault
//! (haex-brain T088), and what a profile that only reads records (haex-brain FR-090).

use std::sync::Arc;

use async_trait::async_trait;

use brain_core::actor::Actor;
use brain_core::lang::Vocabulary;
use brain_core::ports::Timestamp;
use brain_core::ports_fakes::FixedClock;
use brain_core::settings::Settings;
use brain_kb::KbError;
use futures::future::BoxFuture;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{parse_op, run};
use crate::adapters::types::{AdapterStream, ChatRequest};
use crate::adapters::{AdapterError, ProviderAdapter, ProviderModel};
use crate::agent_profiles::resolve::profile_rights;
use crate::agent_profiles::{store, STANDARD_PROFILE_ID};
use crate::brain::tools::test_world::{assistant, World, MASS};
use crate::brain::tools::{
    BrainActions, BrainEnv, OpenVault, PortsKey, ASK, DECIDE, DISAGREEMENTS, KNOWLEDGE_READ_SCOPE,
    PROPOSE, VIEWPOINTS,
};
use crate::chat::session::ActiveSession;
use crate::chat::tools::agent_task::{self, AgentTask};
use crate::chat::tools::native_action::{NativeCall, NativeExecutor};
use crate::chat::tools::permission::PermissionMode;
use crate::error::HaexError;
use crate::instances::vault_paths::VaultPaths;
use crate::mcp_server::grants::OperateLevel;
use crate::storage::providers::ProviderKind;
use crate::storage::query::Query;
use crate::vault_gate::VaultDb;

#[test]
fn a_disagreement_is_listed_until_the_user_settles_it() {
    let world = World::new();
    let found = world.disagreement();
    let claims: Vec<&Value> = found["claims"].as_array().expect("claims").iter().collect();
    assert!(
        claims.iter().all(|claim| claim["quotes"].is_array()),
        "both in full"
    );
    let input = json!({
        "disagreementId": found["id"],
        "decision": "trust",
        "claimId": claims[0]["id"],
        "reason": "gewogen",
    });
    let refused = world.run(&assistant(), DECIDE, input.clone());
    assert!(
        matches!(refused, Err(KbError::NotAllowed { .. })),
        "{refused:?}"
    );
    assert_eq!(world.open().len(), 1);
    let settled = world.run(&Actor::User, DECIDE, input).expect("a decision");
    assert_eq!(settled["status"], "decided");
    assert_eq!(
        settled["decision"],
        json!({ "kind": "trust", "claim": claims[0]["id"] })
    );
    assert_eq!(settled["decision_reason"], "gewogen");
    assert!(world.open().is_empty());

    // Listed again when asked for the settled ones, and corrected.
    let list = json!({ "expert": "Physik", "settled": true });
    let all = world
        .run(&assistant(), DISAGREEMENTS, list.clone())
        .expect("a list");
    assert_eq!(
        all["disagreements"][0]["decision_reason"], "gewogen",
        "{all}"
    );
    let corrected = json!({
        "disagreementId": found["id"],
        "decision": "hold_both",
        "reason": "neu gemessen",
    });
    world
        .run(&Actor::User, DECIDE, corrected)
        .expect("a correction");
    let all = world
        .run(&assistant(), DISAGREEMENTS, list)
        .expect("a list");
    assert_eq!(all["disagreements"][0]["decision_reason"], "neu gemessen");
    assert_eq!(
        all["disagreements"][0]["replaced"][0]["decision_reason"],
        "gewogen"
    );

    // What the question before the next correction shows.
    let id = found["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid");
    let id = brain_core::ids::DisagreementId::from_uuid(id);
    let shown = crate::brain::preview::disagreement(&world.db, &world.env(), id)
        .expect("read")
        .expect("found");
    assert_eq!(shown["decision_reason"], "neu gemessen");
    assert!(
        shown["claims"][0]["quotes"][0]["source"]["locator"].is_string(),
        "{shown}"
    );
    // A term reads as its word; the other atoms stay as they are.
    let vocabulary = brain_core::lang::Vocabulary::builtin().expect("the vocabulary");
    let mut claims = shown["claims"].clone();
    let german = &vocabulary.language("de").expect("german").terms;
    crate::brain::preview::in_words(&mut claims, german);
    let content = &claims[0]["content"]["structured"];
    assert_eq!(content["property"]["value"], "Masse", "{claims}");
    assert_eq!(content["subject"]["value"], "Pendel", "{claims}");
}

#[test]
fn the_other_decisions_are_recorded_as_the_user_said_them() {
    for (fields, status, decision) in [
        (
            json!({ "decision": "hold_both", "reason": "offen" }),
            "decided",
            json!({ "kind": "hold_both" }),
        ),
        (
            json!({ "decision": "own_position", "position": "0,6 kg", "reason": "Mittel" }),
            "decided",
            json!({ "kind": "own_position", "text": "0,6 kg" }),
        ),
        (
            json!({ "decision": "false_alarm" }),
            "dismissed_as_false_alarm",
            Value::Null,
        ),
    ] {
        let world = World::new();
        let mut input = fields;
        input["disagreementId"] = world.disagreement()["id"].clone();
        let settled = world.run(&Actor::User, DECIDE, input).expect("a decision");
        assert_eq!(settled["status"], status);
        assert_eq!(settled["decision"], decision);
        assert!(world.open().is_empty());
    }
}

#[test]
fn a_decision_with_a_missing_or_foreign_field_is_refused() {
    let id = "0b6c1a52-3f1e-4d34-9d3a-6c1b7e3c9a10";
    for fields in [
        json!({ "decision": "trust", "reason": "r" }),
        json!({ "decision": "trust", "claimId": id }),
        json!({ "decision": "hold_both", "claimId": id, "reason": "r" }),
        json!({ "decision": "hold_both" }),
        json!({ "decision": "own_position", "reason": "r" }),
        json!({ "decision": "false_alarm", "reason": "r" }),
        json!({ "decision": "false_alarm", "position": "p" }),
        json!({ "decision": "later", "reason": "r" }),
    ] {
        let mut input = fields;
        input["disagreementId"] = json!(id);
        let error = parse_op(DECIDE, input.clone())
            .expect("an action")
            .expect_err("refused");
        assert_eq!(error.code, "invalid_input", "{input}");
    }
}

#[test]
fn viewpoints_name_who_holds_them() {
    let world = World::new();
    let text = "Müller findet das Pendel schön.";
    let claim = json!({
        "type": "opinion",
        "free_text": text,
        "position": { "holder": "Müller" },
    });
    let input = world.quoted("m.txt", text, claim);
    world.run(&assistant(), PROPOSE, input).expect("a proposal");
    let question = json!({ "question": "Ist das Pendel schön?" });
    let shown = world
        .run(&assistant(), VIEWPOINTS, question)
        .expect("views");
    let positions = shown["viewpoints"][0]["positions"].as_array();
    assert_eq!(positions.expect("positions").len(), 1, "{shown}");
}

#[test]
fn a_model_reads_the_structure_of_a_text() {
    let world = World::new();
    let result = world.propose_with_model(&[MASS]);
    assert_eq!(result["stage"], "integrated", "{result}");
    assert_eq!(
        result["model"],
        json!({ "structured": true, "unusable": [] })
    );
    assert_eq!(world.model.requests().len(), 1);
}

#[test]
fn a_model_that_fails_or_misreads_leaves_the_text_as_written() {
    let wrong = MASS.replace("0.5", "5");
    let without = {
        let world = World::new();
        world
            .run(&assistant(), PROPOSE, world.text())
            .expect("a proposal")
    };
    assert_eq!(without["model"], Value::Null);
    for (answers, says) in [(vec![], "failed"), (vec![&*wrong], "structure_refused")] {
        let world = World::new();
        let result = world.propose_with_model(&answers);
        assert_eq!(result["stage"], without["stage"], "{result}");
        assert_eq!(result["checks"], without["checks"]);
        assert!(result["model"][says].is_string(), "{result}");
        // Asked again right away, a web host refuses.
        assert_eq!(world.fetch.calls(), ["a.txt"]);
    }
}

#[cfg(test)]
#[path = "intake_rights_tests.rs"]
mod rights;
