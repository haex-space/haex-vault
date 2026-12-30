//! The actions about knowledge that disagrees, and an intake with a model, against a real vault
//! (haex-brain T088), and what a profile that only reads records (haex-brain FR-090).

use std::sync::Arc;

use async_trait::async_trait;

use brain_core::actor::Actor;
use brain_core::credibility::Rules;
use brain_core::freshness::FreshnessPolicy;
use brain_core::lang::Vocabulary;
use brain_core::model_identity::ModelIdentity;
use brain_core::ports::{FetchMetadata, Fetched, Timestamp};
use brain_core::ports_fakes::{FakePdfText, FakePermit, FixedClock, MemoryBlobs, ScriptedFetch};
use brain_core::settings::Settings;
use brain_kb::{Env, KbError, KbResult};
use brain_run::ports::ModelPort;
use brain_run::ports_fakes::ScriptedModel;
use futures::future::BoxFuture;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{parse_op, run};
use crate::adapters::types::{AdapterStream, ChatRequest};
use crate::adapters::{AdapterError, ProviderAdapter, ProviderModel};
use crate::agent_profiles::resolve::profile_rights;
use crate::agent_profiles::{store, STANDARD_PROFILE_ID};
use crate::brain::tools::{
    BrainActions, BrainEnv, OpenVault, PortsKey, ADD_PAGE, ASK, DECIDE, DISAGREEMENTS,
    KNOWLEDGE_READ_SCOPE, PROPOSE, VIEWPOINTS,
};
use crate::chat::session::ActiveSession;
use crate::chat::tools::agent_task::{self, AgentTask};
use crate::chat::tools::native_action::{NativeCall, NativeExecutor};
use crate::chat::tools::permission::PermissionMode;
use crate::error::HaexError;
use crate::instances::vault_paths::VaultPaths;
use crate::mcp_server::grants::OperateLevel;
use crate::passwords::test_support::open_test_vault;
use crate::storage::providers::ProviderKind;
use crate::storage::query::Query;
use crate::vault_gate::{VaultDb, VaultGate};

const MASS: &str = r#"{"subject":{"kind":"surface","value":"Pendel"},
    "property":{"kind":"term","value":"mass"},
    "value":{"kind":"measure","value":{"value":0.5,"unit":"kg"}}}"#;

struct World {
    _dir: tempfile::TempDir,
    db: VaultDb,
    device: String,
    permit: FakePermit,
    fetch: ScriptedFetch,
    pdf: FakePdfText,
    blobs: MemoryBlobs,
    clock: FixedClock,
    settings: Settings,
    vocabulary: Vocabulary,
    freshness: FreshnessPolicy,
    rules: Rules,
    model: ScriptedModel,
}

fn identity() -> ModelIdentity {
    ModelIdentity::new("qwen", "qwen", "f", "").expect("an identity")
}

fn assistant() -> Actor {
    Actor::Assistant {
        model_identity_id: identity().id(),
    }
}

impl World {
    /// An open vault with the page "Pendel" of the expert "Physik".
    fn new() -> Self {
        let (dir, database) = open_test_vault();
        let db = VaultGate::new()
            .vault_db(Arc::new(database))
            .expect("a vault handle");
        let device = db
            .read_blocking(|q| {
                q.query_row("SELECT vault_device_uuid FROM known_devices", &[], |row| {
                    row.get::<_, String>(0)
                })
            })
            .expect("read")
            .expect("this device is registered");
        let world = Self {
            _dir: dir,
            db,
            device,
            permit: FakePermit::new(),
            fetch: ScriptedFetch::new(),
            pdf: FakePdfText::new(),
            blobs: MemoryBlobs::new(),
            clock: FixedClock::new(Timestamp::from_unix_seconds(1_800_000_000)),
            settings: Settings::default(),
            vocabulary: Vocabulary::builtin().expect("vocabulary"),
            freshness: FreshnessPolicy::builtin().expect("freshness"),
            rules: Rules::builtin().expect("rules"),
            model: ScriptedModel::new(identity()),
        };
        let page = json!({ "expert": "Physik", "title": "Pendel" });
        world.run(&Actor::User, ADD_PAGE, page).expect("a page");
        world
    }

    fn env(&self) -> Env<'_> {
        Env {
            permit: &self.permit,
            fetch: &self.fetch,
            pdf: &self.pdf,
            blobs: &self.blobs,
            clock: &self.clock,
            settings: &self.settings,
            vocabulary: &self.vocabulary,
            freshness: &self.freshness,
            rules: &self.rules,
            device: &self.device,
        }
    }

    fn call(
        &self,
        actor: &Actor,
        model: Option<&dyn ModelPort>,
        action: &str,
        input: Value,
    ) -> KbResult<Value> {
        self.call_as(actor, model, true, action, input)
    }

    fn call_as(
        &self,
        actor: &Actor,
        model: Option<&dyn ModelPort>,
        reads: bool,
        action: &str,
        input: Value,
    ) -> KbResult<Value> {
        let env = self.env();
        let op = parse_op(action, input)
            .expect("an action")
            .expect("valid input");
        run(&self.db, &env, actor, model, reads, op)
    }

    fn run(&self, actor: &Actor, action: &str, input: Value) -> KbResult<Value> {
        self.call(actor, None, action, input)
    }

    /// The input of a proposal that quotes `text` from the source `locator`, which it serves.
    fn quoted(&self, locator: &str, text: &str, claim: Value) -> Value {
        self.permit.allow(locator);
        self.fetch.respond(
            locator,
            Fetched {
                bytes: text.as_bytes().to_vec(),
                metadata: FetchMetadata {
                    retrieved_from: locator.to_owned(),
                    content_type: Some("text/plain".into()),
                    revision: None,
                },
            },
        );
        let mut input = json!({
            "expert": "Physik",
            "page": "Pendel",
            "type": "measured_value",
            "frame_independent": true,
            "quotes": [{ "source": locator, "text": text, "language": "de" }],
        });
        let claim = claim.as_object().expect("fields").clone();
        input.as_object_mut().expect("an object").extend(claim);
        input
    }

    /// Two sources that give the pendulum different masses; the disagreement they make.
    fn disagreement(&self) -> Value {
        for (locator, written, kg) in [("a.txt", "0,50", 0.5), ("b.txt", "0,70", 0.7)] {
            let mut value: Value = serde_json::from_str(MASS).expect("json");
            value["value"]["value"]["value"] = json!(kg);
            let text = format!("Das Pendel hat die Masse m = {written} kg.");
            let input = self.quoted(locator, &text, json!({ "structured": value }));
            let result = self.run(&assistant(), PROPOSE, input).expect("a proposal");
            assert_eq!(result["stage"], "integrated", "{result}");
        }
        let open = self.open();
        assert_eq!(open.len(), 1, "{open:?}");
        open[0].clone()
    }

    fn open(&self) -> Vec<Value> {
        let input = json!({ "expert": "Physik" });
        let listed = self
            .run(&assistant(), DISAGREEMENTS, input)
            .expect("a list");
        listed["disagreements"].as_array().expect("a list").clone()
    }

    fn text(&self) -> Value {
        let claim = json!({ "free_text": "Das Pendel wiegt ein halbes Kilo." });
        let text = "Das Pendel hat die Masse m = 0,50 kg.";
        self.quoted("a.txt", text, claim)
    }

    fn propose_with_model(&self, answers: &[&str]) -> Value {
        for answer in answers {
            self.model.respond(answer);
        }
        self.call(&assistant(), Some(&self.model), PROPOSE, self.text())
            .expect("a proposal")
    }
}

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
