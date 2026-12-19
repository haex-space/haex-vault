//! Tests for the candidates of a step (spec 055 T024): the models the extension may use, with the
//! highest effort allowed, that fit what the step needs, with the default model first and then in the order
//! of the grants. Reachability is never looked at here.

use std::path::Path;
use std::sync::Arc;

use serde_json::json;
use uuid::Uuid;

use super::candidates::{ceiling, for_step, granted, job_models, model_permissions, Candidate};
use super::effort::Level;
use super::job;
use super::place::Place;
use super::test_support::{model_row, provider, remember, store_models};
use crate::adapters::AttachmentKind;
use crate::extensions::permissions::default_model::set as set_default;
use crate::extensions::permissions::{
    Action, GrantScope, Permission, PermissionKind, PermissionStatus, Target,
};
use crate::extensions::registry::install::install;
use crate::model_capabilities::ModelCapabilities;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::storage::providers::{ProviderCapability, ProviderKind};
use crate::vault_gate::{VaultDb, VaultGate};

struct Vault {
    _dir: tempfile::TempDir,
    db: VaultDb,
    extension: Uuid,
    device: Uuid,
}

fn vault() -> Vault {
    let (dir, db) = open_test_vault();
    let db = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let device = db
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()[0]
        .vault_device_uuid;
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/extension_bundles/good-notes-like.xt"),
    )
    .unwrap();
    let extension = install(&db, &bytes, vec![], false, device, 1)
        .unwrap()
        .ids
        .extension_id;
    Vault {
        _dir: dir,
        db,
        extension,
        device,
    }
}

fn images() -> Option<ModelCapabilities> {
    Some(ModelCapabilities {
        accepted_attachment_kinds: Some(vec![AttachmentKind::Image]),
        ..Default::default()
    })
}

impl Vault {
    fn grant(&self, model: &str, effort: &str, at_ms: i64) {
        remember(
            &self.db,
            self.extension,
            ("model", effort, model),
            "granted",
            at_ms,
        );
    }

    fn candidates(&self, held: Vec<Permission>) -> Vec<Candidate> {
        let (extension, device) = (self.extension, self.device);
        self.db
            .read_blocking(move |q| {
                let permissions = model_permissions(q, extension, device, held)?;
                granted(q, extension, device, &permissions).map_err(Into::into)
            })
            .unwrap()
    }

    fn ids(&self, held: Vec<Permission>) -> Vec<(String, Level)> {
        self.candidates(held)
            .into_iter()
            .map(|c| (c.model.name, c.ceiling))
            .collect()
    }
}

#[test]
fn only_granted_models_are_candidates_with_the_highest_effort_allowed() {
    let v = vault();
    let server = provider(ProviderKind::ApiKey, Some("http://localhost:8080/v1"), None);
    let rows = [
        model_row(&server, "a", None),
        model_row(&server, "b", None),
        model_row(&server, "c", None),
    ];
    store_models(&v.db, &server, &rows);
    v.grant(&rows[0].id, "low", 1);
    v.grant(&rows[0].id, "high", 1);
    v.grant(&rows[1].id, "none", 2);

    assert_eq!(
        v.ids(vec![]),
        [("a".to_owned(), Level::High), ("b".to_owned(), Level::None)]
    );
}

#[test]
fn a_ceiling_may_be_one_of_the_efforts_above_high() {
    let v = vault();
    let server = provider(ProviderKind::ApiKey, Some("http://localhost:8080/v1"), None);
    let rows = [model_row(&server, "a", None), model_row(&server, "b", None)];
    store_models(&v.db, &server, &rows);
    v.grant(&rows[0].id, "xhigh", 1);
    v.grant(&rows[1].id, "max", 2);

    let mut granted = v.ids(vec![]);
    granted.sort();
    assert_eq!(
        granted,
        [("a".to_owned(), Level::XHigh), ("b".to_owned(), Level::Max)]
    );
}

#[test]
fn a_denial_of_a_model_takes_it_away_whatever_its_effort() {
    let v = vault();
    let server = provider(ProviderKind::ApiKey, Some("http://localhost:8080/v1"), None);
    let rows = [model_row(&server, "a", None), model_row(&server, "b", None)];
    store_models(&v.db, &server, &rows);
    v.grant("*", "high", 1);
    // A denial of `medium` alone would leave `high` allowed and a wish of `low` denied.
    remember(
        &v.db,
        v.extension,
        ("model", "medium", &rows[0].id),
        "denied",
        2,
    );

    assert_eq!(v.ids(vec![]), [("b".to_owned(), Level::High)]);
}

#[test]
fn every_chat_model_counts_for_a_grant_of_all_agents_too_but_no_transcription_and_no_orphan() {
    let v = vault();
    let server = provider(ProviderKind::ApiKey, Some("http://localhost:8080/v1"), None);
    let agent = provider(
        ProviderKind::CliDelegate,
        Some("/usr/bin/claude"),
        Some("x"),
    );
    let mut whisper = provider(ProviderKind::Local, None, None);
    whisper.capability = ProviderCapability::Transcription;
    store_models(&v.db, &server, &[model_row(&server, "a", None)]);
    store_models(&v.db, &agent, &[model_row(&agent, "claude", None)]);
    store_models(&v.db, &whisper, &[model_row(&whisper, "whisper", None)]);
    // A model whose provider is gone (a sync that has not caught up).
    let gone = provider(ProviderKind::ApiKey, Some("http://localhost:1/v1"), None);
    let orphan = model_row(&gone, "orphan", None);
    v.db.write_blocking(move |tx| crate::storage::models::upsert_model(tx, &orphan).map(drop))
        .unwrap();
    v.grant("*", "medium", 1);

    let mut granted = v.ids(vec![]);
    granted.sort();
    assert_eq!(
        granted,
        [
            ("a".to_owned(), Level::Medium),
            ("claude".to_owned(), Level::Medium)
        ]
    );
    let all =
        v.db.read_blocking(|q| job_models(q).map_err(Into::into))
            .unwrap();
    assert_eq!(all.len(), 2);
    // Only the subscription is an agent, and it talks to its vendor: a destination outside the device.
    let agents: Vec<_> = all.iter().filter(|m| m.runs_agent()).collect();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].name, "claude");
    assert!(agents[0].place.needs_consent());
}

#[test]
fn a_provider_that_is_switched_off_offers_no_model_and_offers_them_again_when_on() {
    let v = vault();
    let server = provider(ProviderKind::ApiKey, Some("http://localhost:8080/v1"), None);
    store_models(&v.db, &server, &[model_row(&server, "a", None)]);
    v.grant("*", "medium", 1);
    let id = server.id;
    let names = |v: &Vault| -> Vec<String> {
        v.db.read_blocking(|q| job_models(q).map_err(Into::into))
            .unwrap()
            .into_iter()
            .map(|m| m.name)
            .collect()
    };
    assert_eq!(names(&v), ["a"]);

    v.db.write_blocking(move |tx| crate::storage::providers::set_enabled(tx, id, false).map(drop))
        .unwrap();
    assert!(names(&v).is_empty(), "off: no model is offered to a job");
    assert!(v.ids(vec![]).is_empty(), "off: and none is granted");

    v.db.write_blocking(move |tx| crate::storage::providers::set_enabled(tx, id, true).map(drop))
        .unwrap();
    assert_eq!(names(&v), ["a"], "on again: the grant still holds");
}

#[test]
fn a_hidden_model_is_offered_to_no_job_and_is_offered_again_when_shown() {
    let v = vault();
    let server = provider(ProviderKind::ApiKey, Some("http://localhost:8080/v1"), None);
    store_models(
        &v.db,
        &server,
        &[model_row(&server, "a", None), model_row(&server, "b", None)],
    );
    v.grant("*", "medium", 1);
    let id = server.id;
    let names = |v: &Vault| -> Vec<String> {
        v.db.read_blocking(|q| job_models(q).map_err(Into::into))
            .unwrap()
            .into_iter()
            .map(|m| m.name)
            .collect()
    };
    assert_eq!(names(&v), ["a", "b"]);

    let hidden: std::collections::BTreeSet<String> = [format!("{id}:a")].into_iter().collect();
    let to_store = hidden.clone();
    v.db.write_blocking(move |tx| crate::storage::hidden_models::store(tx, id, &to_store))
        .unwrap();
    assert_eq!(names(&v), ["b"], "hidden: not offered to a job");
    assert_eq!(
        v.ids(vec![])
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["b"],
        "hidden: and not granted either"
    );

    v.db.write_blocking(move |tx| {
        crate::storage::hidden_models::store(tx, id, &std::collections::BTreeSet::new())
    })
    .unwrap();
    assert_eq!(names(&v), ["a", "b"], "shown again: back among the offers");
}

#[test]
fn the_default_comes_first_then_the_time_of_the_grant_then_a_grant_for_the_session() {
    let v = vault();
    let server = provider(ProviderKind::ApiKey, Some("http://localhost:8080/v1"), None);
    let rows: Vec<_> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|name| model_row(&server, name, None))
        .collect();
    store_models(&v.db, &server, &rows);
    v.grant(&rows[0].id, "low", 30);
    v.grant(&rows[1].id, "low", 10);
    v.grant(&rows[2].id, "low", 20);
    v.grant(&rows[3].id, "low", 5);
    let default = rows[2].id.clone();
    let extension = v.extension;
    v.db.write_blocking(move |tx| set_default(tx, extension, &default).map_err(Into::into))
        .unwrap();
    let held = Permission {
        kind: PermissionKind::Model,
        action: Action::Effort(Level::Low),
        target: Target::Model(rows[4].id.clone()),
        status: PermissionStatus::Granted,
        scope: GrantScope::Vault,
    };

    let names: Vec<String> = v.ids(vec![held]).into_iter().map(|(n, _)| n).collect();

    // c is the default; then d (5), b (10) and a (30) by grant time; e is held for the session only.
    assert_eq!(names, ["c", "d", "b", "a", "e"]);
}

#[test]
fn a_step_with_images_goes_only_to_models_that_take_images() {
    let v = vault();
    let server = provider(ProviderKind::ApiKey, Some("http://localhost:8080/v1"), None);
    let texts_only = Some(ModelCapabilities {
        accepted_attachment_kinds: Some(vec![]),
        ..Default::default()
    });
    let rows = [
        model_row(&server, "vision", images()),
        model_row(&server, "text", texts_only),
        model_row(&server, "unknown", None),
    ];
    store_models(&v.db, &server, &rows);
    v.grant("*", "low", 1);
    let all = v.candidates(vec![]);
    let step = |value| job::parse(&value).unwrap().steps.remove(0);
    let format = json!({ "name": "f", "version": 1, "schema": { "type": "object" } });
    let read = step(json!({ "steps": [{
        "id": "read", "needs": ["text", "image"], "instruction": "Lies.",
        "input": { "images": [{ "mimeType": "image/png", "data": "iVBORw0KGgo=" }] },
        "format": format,
    }]}));
    let fix = step(json!({ "steps": [{
        "id": "fix", "needs": ["text"], "instruction": "Korrigiere.",
        "input": { "text": "Tsest" }, "format": format,
    }]}));

    let names =
        |list: Vec<Candidate>| -> Vec<String> { list.into_iter().map(|c| c.model.name).collect() };
    // A model nobody knows about takes no image (FR-019).
    assert_eq!(names(for_step(&all, &read)), ["vision"]);
    assert_eq!(names(for_step(&all, &fix)), ["text", "unknown", "vision"]);
}

#[test]
fn codex_stays_for_text_but_not_for_image_steps() {
    let v = vault();
    let server = provider(ProviderKind::ApiKey, Some("http://localhost:8080/v1"), None);
    let mut codex_provider = provider(ProviderKind::CliDelegate, Some("codex"), Some("auth"));
    codex_provider.adapter = Some("codex".to_owned());
    let vision = model_row(&server, "vision", images());
    let codex = model_row(&codex_provider, "codex", images());
    store_models(&v.db, &server, std::slice::from_ref(&vision));
    store_models(&v.db, &codex_provider, std::slice::from_ref(&codex));
    v.grant("*", "low", 1);

    let all = v.candidates(vec![]);
    let step = |value| job::parse(&value).unwrap().steps.remove(0);
    let format = json!({ "name": "f", "version": 1, "schema": { "type": "object" } });
    let read = step(json!({ "steps": [{
        "id": "read", "needs": ["text", "image"], "instruction": "Lies.",
        "input": { "images": [{ "mimeType": "image/png", "data": "iVBORw0KGgo=" }] },
        "format": format,
    }]}));
    let fix = step(json!({ "steps": [{
        "id": "fix", "needs": ["text"], "instruction": "Korrigiere.",
        "input": { "text": "Tsest" }, "format": format,
    }]}));

    let names = |list: Vec<Candidate>| {
        let mut names: Vec<String> = list.into_iter().map(|c| c.model.name).collect();
        names.sort();
        names
    };
    assert_eq!(names(for_step(&all, &read)), ["vision"]);
    assert_eq!(names(for_step(&all, &fix)), ["codex", "vision"]);
}

#[test]
fn a_ceiling_needs_every_effort_below_it() {
    let model = "6f1c1d52-3a8b-4f0e-9c55-0a1b2c3d4e5f:m";
    let row = |action, status| Permission {
        kind: PermissionKind::Model,
        action: Action::Effort(action),
        target: Target::Model(model.to_owned()),
        status,
        scope: GrantScope::Vault,
    };
    let device = Uuid::new_v4();
    assert_eq!(ceiling(&[], model, device), None);
    assert_eq!(
        ceiling(
            &[row(Level::Medium, PermissionStatus::Granted)],
            model,
            device
        ),
        Some(Level::Medium)
    );
    assert_eq!(
        ceiling(
            &[
                row(Level::High, PermissionStatus::Granted),
                row(Level::Low, PermissionStatus::Denied)
            ],
            model,
            device
        ),
        None
    );
    assert_eq!(
        ceiling(&[row(Level::High, PermissionStatus::Ask)], model, device),
        None
    );
}

#[test]
fn a_local_model_is_a_candidate_for_text_and_passed_over_for_images_without_consent() {
    let v = vault();
    let installed = provider(ProviderKind::Local, None, None);
    let row = model_row(
        &installed,
        "qwen3-4b",
        Some(ModelCapabilities::local("qwen3-4b")),
    );
    store_models(&v.db, &installed, &[row]);
    v.grant("*", "low", 1);
    let all = v.candidates(vec![]);
    let step = |value| job::parse(&value).unwrap().steps.remove(0);
    let format = json!({ "name": "f", "version": 1, "schema": { "type": "object" } });
    let read = step(json!({ "steps": [{
        "id": "read", "needs": ["text", "image"], "instruction": "Lies.",
        "input": { "images": [{ "mimeType": "image/png", "data": "iVBORw0KGgo=" }] },
        "format": format,
    }]}));
    let fix = step(json!({ "steps": [{
        "id": "fix", "needs": ["text"], "instruction": "Korrigiere.",
        "input": { "text": "Tsest" }, "format": format,
    }]}));

    // Its capabilities say so today; the pick depends on them, not on where the model comes from.
    assert_eq!(for_step(&all, &fix).len(), 1);
    assert!(for_step(&all, &read).is_empty());
    // It never leaves the device, so no consent is asked for it (FR-015).
    assert_eq!(all[0].model.place, Place::ThisDevice);
}
