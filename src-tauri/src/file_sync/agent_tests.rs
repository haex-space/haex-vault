//! Agents managing sync rules (spec 061 US5, scenarios 1–5, FR-035, FR-036): nothing without
//! "Sync-Regeln verwalten"; reading runs without a question; creating, changing and deleting wait
//! for the user every time, and without a yes nothing changes; haex-vault's own places and contacts'
//! shares are refused before anyone is asked.

// These tests insert devices directly, which the CRDT write path does not expose.
#![allow(clippy::disallowed_methods)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use haex_crdt::rusqlite::params;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{SyncRulesAgent, SyncRulesEnv};
use crate::chat::tools::native_action::{NativeCall, NativeError, NativeExecutor};
use crate::chat::tools::permission::PermissionMode;
use crate::file_sync::agent_confirm::{
    SyncRuleConfirm, SyncRuleConfirmAction, SyncRuleConfirmRequest,
};
use crate::file_sync::commands;
use crate::file_sync::model::{
    SyncRuleDeleteMode, SyncRuleDirection, SyncRuleDraft, SyncRulePlace,
};
use crate::file_sync::rules::SyncRuleError;
use crate::file_sync::service::CancelHold;
use crate::files::local::OwnPlaces;
use crate::files::SourceRef;
use crate::remote_storage::test_support::vault;
use crate::vault_gate::VaultDb;

#[path = "agent_confirmation_tests.rs"]
mod confirmation;
#[path = "agent_file_rules_tests.rs"]
mod file_rules;
#[path = "agent_refusals_tests.rs"]
mod refusals;

const DEVICE: &str = "11111111-1111-4111-8111-111111111111";
const OWN: &str = "/data/haex-vault";

struct FakeEnv {
    db: VaultDb,
    confirm: SyncRuleConfirm,
    /// What the session heard: `stop:<id>` and `reload:<id or ->`.
    session: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl SyncRulesEnv for FakeEnv {
    async fn vault(&self) -> Result<(VaultDb, String), SyncRuleError> {
        Ok((self.db.clone(), DEVICE.to_owned()))
    }

    fn own(&self) -> OwnPlaces {
        OwnPlaces::new(vec![PathBuf::from(OWN)])
    }

    fn confirm(&self) -> &SyncRuleConfirm {
        &self.confirm
    }

    async fn stop(&self, id: &str) -> CancelHold {
        self.session
            .lock()
            .expect("session")
            .push(format!("stop:{id}"));
        CancelHold {
            id: id.to_owned(),
            session: None,
        }
    }

    fn reload(&self, stopped: Option<CancelHold>) {
        self.session.lock().expect("session").push(format!(
            "reload:{}",
            stopped.as_ref().map_or("-", |hold| &hold.id)
        ));
    }
}

/// A vault with this device, an agent over it whose window answers every confirmation with
/// `answer`, and the confirmations it saw.
struct Scene {
    _dir: tempfile::TempDir,
    db: VaultDb,
    agent: SyncRulesAgent<FakeEnv>,
    answer: Arc<AtomicBool>,
    asked: Arc<Mutex<Vec<SyncRuleConfirmRequest>>>,
    session: Arc<Mutex<Vec<String>>>,
}

impl Scene {
    fn new() -> Self {
        Self::with_confirm(SyncRuleConfirm::with_timeout(Duration::from_secs(5)), true)
    }

    /// `answering`: whether the window answers at all.
    fn with_confirm(confirm: SyncRuleConfirm, answering: bool) -> Self {
        let (dir, db) = vault();
        db.write_blocking(|tx| {
            tx.execute(
                "INSERT INTO known_devices (installation_uuid, vault_device_uuid, alias, first_seen) \
                 VALUES ('inst', ?1, NULL, 0)",
                params![DEVICE],
            )?;
            Ok(())
        })
        .expect("device");
        let answer = Arc::new(AtomicBool::new(true));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (seen, given, window) = (Arc::clone(&asked), Arc::clone(&answer), confirm.clone());
        confirm.set_emitter(Arc::new(move |request: &SyncRuleConfirmRequest| {
            seen.lock().expect("asked").push(request.clone());
            if answering {
                window.answer(&request.request_id, given.load(Ordering::SeqCst));
            }
            true
        }));
        let session = Arc::new(Mutex::new(Vec::new()));
        let agent = SyncRulesAgent::builtin(FakeEnv {
            db: db.clone(),
            confirm,
            session: Arc::clone(&session),
        });
        Self {
            _dir: dir,
            db,
            agent,
            answer,
            asked,
            session,
        }
    }

    fn permit(&self, on: bool) {
        crate::agent_profiles::test_support::edit_standard(&self.db, move |rights| {
            rights.files.sync_rules = on;
        });
    }

    fn answer(&self, yes: bool) {
        self.answer.store(yes, Ordering::SeqCst);
    }

    async fn run_in(
        &self,
        mode: PermissionMode,
        action: &str,
        input: Value,
        cancel: &CancellationToken,
    ) -> Result<Value, NativeError> {
        self.agent
            .run(action, input, &NativeCall::builtin(mode), cancel)
            .await
            .map(|reply| reply.result)
    }

    async fn run(&self, action: &str, input: Value) -> Result<Value, NativeError> {
        self.run_in(
            PermissionMode::Manual,
            action,
            input,
            &CancellationToken::new(),
        )
        .await
    }

    /// A rule stored by the user, without the agent.
    async fn stored(&self, source: &str, target: &str) -> String {
        commands::create(
            &self.db,
            DEVICE,
            &OwnPlaces::new(vec![]),
            draft(source, target),
        )
        .await
        .expect("stored")
        .id
    }

    async fn rules(&self) -> Vec<String> {
        commands::list(&self.db, DEVICE, None)
            .await
            .expect("list")
            .into_iter()
            .map(|view| view.rule.name)
            .collect()
    }

    fn asked(&self) -> Vec<SyncRuleConfirmRequest> {
        self.asked.lock().expect("asked").clone()
    }

    fn session(&self) -> Vec<String> {
        self.session.lock().expect("session").clone()
    }
}

fn draft(source: &str, target: &str) -> SyncRuleDraft {
    let place = |path: &str| SyncRulePlace {
        location: SourceRef::Device,
        path: path.to_owned(),
    };
    SyncRuleDraft {
        name: "Fotos".to_owned(),
        source: place(source),
        target: place(target),
        source_kind: None,
        direction: SyncRuleDirection::SourceToTarget,
        delete_mode: SyncRuleDeleteMode::Keep,
        interval_secs: 900,
        enabled: true,
        allow_decrypted: false,
    }
}

fn json_of(draft: &SyncRuleDraft) -> Value {
    serde_json::to_value(draft).expect("json")
}

// ---- the kind of the source (spec 074 research R2, R9) ----

use crate::file_sync::model::SyncRuleSourceKind;

fn without_the_kind(draft: &SyncRuleDraft) -> Value {
    let mut value = json_of(draft);
    value
        .as_object_mut()
        .expect("an object")
        .remove("sourceKind");
    value
}
