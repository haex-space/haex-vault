//! The knowledge base on a real temporary vault for the tests of this module: the page "Pendel" of
//! the expert "Physik", sources that are served without a network, and a scripted model.

use std::sync::Arc;

use brain_core::actor::Actor;
use brain_core::credibility::Rules;
use brain_core::freshness::FreshnessPolicy;
use brain_core::lang::Vocabulary;
use brain_core::model_identity::ModelIdentity;
use brain_core::ports::{FetchMetadata, Fetched, Timestamp};
use brain_core::ports_fakes::{FakePdfText, FakePermit, FixedClock, MemoryBlobs, ScriptedFetch};
use brain_core::settings::Settings;
use brain_kb::{Env, KbResult};
use brain_run::ports::ModelPort;
use brain_run::ports_fakes::ScriptedModel;
use serde_json::{json, Value};

use super::ops::{parse_op, run};
use super::{ADD_PAGE, DISAGREEMENTS, PROPOSE};
use crate::passwords::test_support::open_test_vault;
use crate::storage::query::Query;
use crate::vault_gate::{VaultDb, VaultGate};

pub const MASS: &str = r#"{"subject":{"kind":"surface","value":"Pendel"},
    "property":{"kind":"term","value":"mass"},
    "value":{"kind":"measure","value":{"value":0.5,"unit":"kg"}}}"#;

pub struct World {
    _dir: tempfile::TempDir,
    pub db: VaultDb,
    pub device: String,
    pub permit: FakePermit,
    pub fetch: ScriptedFetch,
    pub pdf: FakePdfText,
    pub blobs: MemoryBlobs,
    pub clock: FixedClock,
    pub settings: Settings,
    pub vocabulary: Vocabulary,
    pub freshness: FreshnessPolicy,
    pub rules: Rules,
    pub model: ScriptedModel,
}

pub fn identity() -> ModelIdentity {
    ModelIdentity::new("qwen", "qwen", "f", "").expect("an identity")
}

pub fn assistant() -> Actor {
    Actor::Assistant {
        model_identity_id: identity().id(),
    }
}

impl World {
    /// An open vault with the page "Pendel" of the expert "Physik".
    pub fn new() -> Self {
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

    pub fn env(&self) -> Env<'_> {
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

    pub fn call(
        &self,
        actor: &Actor,
        model: Option<&dyn ModelPort>,
        action: &str,
        input: Value,
    ) -> KbResult<Value> {
        self.call_as(actor, model, true, action, input)
    }

    pub fn call_as(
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

    pub fn run(&self, actor: &Actor, action: &str, input: Value) -> KbResult<Value> {
        self.call(actor, None, action, input)
    }

    /// The input of a proposal that quotes `text` from the source `locator`, which it serves.
    pub fn quoted(&self, locator: &str, text: &str, claim: Value) -> Value {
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
    pub fn disagreement(&self) -> Value {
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

    pub fn open(&self) -> Vec<Value> {
        let input = json!({ "expert": "Physik" });
        let listed = self
            .run(&assistant(), DISAGREEMENTS, input)
            .expect("a list");
        listed["disagreements"].as_array().expect("a list").clone()
    }

    pub fn text(&self) -> Value {
        let claim = json!({ "free_text": "Das Pendel wiegt ein halbes Kilo." });
        let text = "Das Pendel hat die Masse m = 0,50 kg.";
        self.quoted("a.txt", text, claim)
    }

    pub fn propose_with_model(&self, answers: &[&str]) -> Value {
        for answer in answers {
            self.model.respond(answer);
        }
        self.call(&assistant(), Some(&self.model), PROPOSE, self.text())
            .expect("a proposal")
    }
}
