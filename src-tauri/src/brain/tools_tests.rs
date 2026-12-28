//! Tests for the knowledge-base actions of the built-in agent (haex-brain T068).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use brain_core::error::PortError;
use brain_core::ports::{PermitPort, PortResult};
use brain_core::settings::Settings;
use brain_kb::KbError;
use brain_sources::archive::SourcesError;
use futures::future::BoxFuture;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::grant::GrantedPermit;
use super::ops::{parse_op, Op};
use super::*;
use crate::agent_browser::sites::Site;
use crate::caller::Caller;
use crate::chat::tools::action_tool::AgentActionDef;
use crate::chat::tools::native_action::{NativeActionTool, NativeExecutors};
use crate::chat::tools::permission::{decide_call, Decision, PermissionMode};
use crate::chat::tools::profile_gate::permits;
use crate::chat::tools::Tool;
use crate::mcp_server::grants::{
    default_rights, offers, OperateLevel, Reach, Rights, SiteGrant, SiteLevel,
};
use crate::passwords::test_support::open_test_vault;
use crate::storage::query::Query;
use crate::vault_gate::VaultGate;

/// An app without an open vault: the calls tested here never reach it.
struct NoVault;

impl BrainEnv for NoVault {
    fn database(&self) -> Result<VaultDb, HaexError> {
        Err(HaexError::VaultClosed)
    }

    fn open_vault<'a>(&'a self, _db: &'a VaultDb) -> BoxFuture<'a, Result<OpenVault, HaexError>> {
        Box::pin(async { Err(HaexError::VaultClosed) })
    }
}

/// The scope and effect each action has in `src/lib/actions/brainActions.ts`.
fn scope_of(id: &str) -> &'static str {
    if READ_ACTION_IDS.contains(&id) {
        KNOWLEDGE_READ_SCOPE
    } else if PROPOSE_ACTION_IDS.contains(&id) {
        KNOWLEDGE_PROPOSE_SCOPE
    } else {
        KNOWLEDGE_USER_SCOPE
    }
}

fn effect_of(id: &str) -> &'static str {
    match id {
        "brain.ask"
        | "brain.search"
        | "brain.where.from"
        | "brain.disagreements"
        | "brain.viewpoints"
        | "brain.proposals" => "read",
        _ => "write",
    }
}

fn def(id: &str) -> AgentActionDef {
    serde_json::from_value(json!({
        "toolName": id.replace('.', "_"),
        "actionId": id,
        "description": "d",
        "inputSchema": { "type": "object" },
        "effect": effect_of(id),
        "runner": "native",
        "scope": scope_of(id),
    }))
    .expect("a valid definition")
}

/// The executor registered as `setup()` does, and one tool per action.
fn registered() -> (NativeExecutors, Vec<NativeActionTool>) {
    let executors = NativeExecutors::default();
    let executor = Arc::new(BrainActions::new(NoVault));
    executors.add(executor.clone());
    let tools = BRAIN_ACTION_IDS
        .iter()
        .map(|id| NativeActionTool::new(def(id), executor.clone(), executors.clone()))
        .collect();
    (executors, tools)
}

#[test]
fn the_scopes_split_every_action_once() {
    let mut split: Vec<&str> = [READ_ACTION_IDS, PROPOSE_ACTION_IDS, USER_ACTION_IDS].concat();
    split.sort_unstable();
    let mut all = BRAIN_ACTION_IDS.to_vec();
    all.sort_unstable();
    assert_eq!(split, all);
}

#[test]
fn a_cancellation_during_a_brain_write_rolls_back_the_transaction() {
    let (_dir, database) = open_test_vault();
    let db = VaultGate::new()
        .vault_db(Arc::new(database))
        .expect("vault handle");
    let cancel = CancellationToken::new();
    let cancellable = CancellableDb {
        db: &db,
        cancel: cancel.clone(),
    };
    let write_ran = AtomicBool::new(false);

    let result: Result<(), KbError> = Transactions::write(&cancellable, |tx| {
        tx.execute(
            "CREATE TABLE cancelled_write_no_sync (id TEXT PRIMARY KEY NOT NULL)",
            &[],
        )
        .map_err(|error| KbError::Store(StoreError::Crdt(error)))?;
        write_ran.store(true, Ordering::SeqCst);
        cancel.cancel();
        Ok(())
    });

    assert!(result.is_err(), "cancelled writes must roll back");
    assert!(write_ran.load(Ordering::SeqCst), "write closure should run");
    let exists = db
        .read_blocking(|reader| {
            reader.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
                &[&"cancelled_write_no_sync"],
                |row| row.get::<_, bool>(0),
            )
        })
        .expect("read after rollback")
        .unwrap_or(false);
    assert!(!exists, "cancelled schema writes must roll back");
}

#[test]
fn knowledge_actions_require_explicit_profile_rights_for_the_built_in_agent() {
    let (executors, tools) = registered();
    let mut ids = executors.ids();
    ids.retain(|id| id.starts_with("brain."));
    ids.sort_unstable();
    let mut expected = BRAIN_ACTION_IDS.to_vec();
    expected.sort_unstable();
    assert_eq!(ids, expected, "the executor runs every action");
    for rights in [default_rights(), Rights::default()] {
        for tool in &tools {
            assert!(permits(&rights, tool).is_err(), "{}", tool.name());
        }
    }
    let mut granted = Rights::default();
    for scope in KNOWLEDGE_SCOPES {
        granted
            .operate
            .insert(scope.to_owned(), OperateLevel::Write);
    }
    crate::mcp_server::grants::validate(&granted)
        .expect("knowledge rights are valid profile rights");
    let stored =
        crate::mcp_server::grant_rows::rights_of(crate::mcp_server::grant_rows::rows_of(&granted));
    for tool in &tools {
        assert!(permits(&stored, tool).is_ok(), "{}", tool.name());
    }
    let names: Vec<&str> = tools.iter().map(|tool| tool.name()).collect();
    for name in [
        "brain_ask",
        "brain_search",
        "brain_where_from",
        "brain_verify",
        "brain_disagreements",
        "brain_viewpoints",
        "brain_propose",
        "brain_proposals",
        "brain_add_page",
        "brain_decide",
        "brain_rate_source",
        "brain_keep_full_copy",
    ] {
        assert!(names.contains(&name), "{name} as the contract names it");
    }
}

#[test]
fn one_profile_snapshot_cannot_combine_knowledge_and_browser_grants() {
    let mut knowledge_only = Rights::default();
    knowledge_only
        .operate
        .insert(KNOWLEDGE_READ_SCOPE.to_owned(), OperateLevel::Read);
    let browser_only = Rights {
        browser: Some(rights(Some(SiteLevel::Operate), None)),
        ..Rights::default()
    };

    let site = "https://example.org/page";
    assert!(profile_allows_scope(
        &knowledge_only,
        KNOWLEDGE_READ_SCOPE,
        false
    ));
    assert!(!granted(knowledge_only.browser.as_ref(), site));
    assert!(!profile_allows_scope(
        &browser_only,
        KNOWLEDGE_READ_SCOPE,
        false
    ));
    assert!(granted(browser_only.browser.as_ref(), site));
}

#[test]
fn no_action_is_offered_to_an_external_agent() {
    let (executors, _) = registered();
    let mut rights = default_rights();
    for scope in KNOWLEDGE_SCOPES {
        rights.operate.insert(scope.to_owned(), OperateLevel::Write);
    }
    let reach = Reach {
        native: executors.external_ids(),
        ..Reach::default()
    };
    let catalog: Vec<AgentActionDef> = BRAIN_ACTION_IDS.iter().map(|id| def(id)).collect();
    assert!(offers(&rights, &reach, &catalog).is_empty());
}

#[test]
fn the_user_actions_require_approval_but_plan_still_blocks_their_writes() {
    let (_, tools) = registered();
    for tool in &tools {
        let user = USER_ACTION_IDS.contains(&tool.action_definition().unwrap().action_id.as_str());
        assert_eq!(tool.always_ask(), user, "{}", tool.name());
        if user {
            assert!(tool.plan_blocks_when_always_asking());
            for mode in [PermissionMode::Manual, PermissionMode::Auto] {
                assert_eq!(
                    decide_call(mode, tool),
                    Decision::Ask,
                    "{} in {mode:?}",
                    tool.name()
                );
            }
            assert_eq!(decide_call(PermissionMode::Plan, tool), Decision::Deny);
        }
    }
}

async fn run_as(caller: Caller, action_id: &str, input: Value) -> NativeError {
    let call = NativeCall {
        caller,
        mode: PermissionMode::Auto,
    };
    BrainActions::new(NoVault)
        .run(action_id, input, &call, &CancellationToken::new())
        .await
        .expect_err("refused")
}

#[tokio::test]
async fn an_agent_cannot_create_a_page() {
    let input = json!({ "expert": "Physik", "title": "Pendel" });
    for caller in [
        Caller::ExternalAgent {
            id: Uuid::new_v4().to_string(),
        },
        Caller::Extension { id: "ext".into() },
    ] {
        let error = run_as(caller, ADD_PAGE, input.clone()).await;
        assert_eq!(error.code, "forbidden_for_agents");
    }
}

#[tokio::test]
async fn no_action_removes_content_permanently() {
    for id in BRAIN_ACTION_IDS {
        for word in ["remov", "delet", "history", "purge"] {
            assert!(!id.contains(word), "{id}");
        }
    }
    let error = run_as(
        Caller::BuiltinAgent,
        "brain.history.remove",
        json!({ "id": Uuid::new_v4(), "reason": "r" }),
    )
    .await;
    assert_eq!(error.code, "unknown_action");
}

#[test]
fn input_is_read_per_action() {
    let parse = |id, input| {
        parse_op(id, input)
            .expect("an action")
            .expect("valid input")
    };
    assert!(matches!(
        parse(ADD_PAGE, json!({ "expert": "Physik", "title": "Pendel" })),
        Op::AddPage {
            kind: brain_store::wiki_repo::PageKind::Concept,
            ..
        }
    ));
    assert!(matches!(
        parse(SEARCH, json!({ "terms": "Pendel" })),
        Op::Search {
            query: brain_kb::read::Query::Terms(_),
            ..
        }
    ));
    let invalid = parse_op(
        SEARCH,
        json!({ "terms": "a", "subject": { "kind": "term", "value": "b" } }),
    );
    assert_eq!(
        invalid.expect("an action").unwrap_err().code,
        "invalid_input"
    );
    let stage = parse_op(PROPOSALS, json!({ "stage": "later" })).expect("an action");
    assert_eq!(stage.unwrap_err().field.as_deref(), Some("stage"));
    assert!(parse(ASK, json!({ "question": "q" })).may_fetch());
    assert!(!parse(PROPOSALS, json!({})).may_fetch());
    assert!(parse_op("brain.unknown", json!({})).is_none());
}

fn rights(all: Option<SiteLevel>, blocked: Option<&str>) -> BrowserRights {
    let mut sites = BTreeMap::new();
    if let Some(site) = blocked {
        sites.insert(
            Site::parse(site).expect("a site"),
            SiteGrant {
                level: SiteLevel::Blocked,
                fill_remembered: false,
            },
        );
    }
    BrowserRights {
        all,
        sites,
        ..BrowserRights::default()
    }
}

#[test]
fn a_network_source_needs_the_browser_rights_of_the_profile() {
    let web = "https://example.org/page";
    assert!(!granted(None, web), "no browser group gives nothing");
    assert!(!granted(Some(&rights(None, None)), web), "an unlisted site");
    assert!(granted(Some(&rights(Some(SiteLevel::Read), None)), web));
    let blocked = rights(Some(SiteLevel::Operate), Some("https://example.org"));
    assert!(!granted(Some(&blocked), web), "a blocked site never");
    assert!(!granted(
        Some(&rights(Some(SiteLevel::Operate), None)),
        "ssh://example.org/repo"
    ));
    for local in [
        "/srv/notes/a.txt",
        "notes.txt",
        "file:///tmp/a.pdf",
        "C:\\notes.txt",
    ] {
        assert!(granted(None, local), "{local} reaches no network");
    }
}

struct Permits(bool);

impl PermitPort for Permits {
    fn is_permitted(&self, _locator: &str) -> PortResult<bool> {
        Ok(self.0)
    }
}

#[test]
fn a_source_is_permitted_only_with_both_the_brain_permit_and_the_grant() {
    let all = rights(Some(SiteLevel::Read), None);
    let check = |permit: bool, browser: Option<&BrowserRights>| {
        GrantedPermit {
            may_record: true,
            permit: &Permits(permit),
            browser,
        }
        .is_permitted("https://example.org")
        .expect("answers")
    };
    assert!(check(true, Some(&all)));
    assert!(!check(true, None));
    assert!(!check(false, Some(&all)));
}

#[test]
fn a_refused_source_says_which_check_refused_it() {
    let refusal = |browser: Option<&BrowserRights>| {
        refused(
            KbError::Sources(SourcesError::Port(PortError::NotPermitted {
                locator: "https://example.org".into(),
            })),
            browser,
        )
    };
    assert_eq!(refusal(None).code, "not_allowed");
    assert!(refusal(None).message.contains("agent profile"));
    let all = rights(Some(SiteLevel::Read), None);
    assert_eq!(refusal(Some(&all)).code, "source_not_permitted");
}

#[test]
fn the_ports_of_the_open_vault_are_kept_until_vault_device_or_settings_change() {
    let dir = tempfile::tempdir().expect("tempdir");
    let slot = Mutex::new(None);
    let key = PortsKey {
        vault: "v".into(),
        device: Uuid::new_v4(),
        settings: Settings::default(),
    };
    let open = |key: &PortsKey| OpenVault {
        key: key.clone(),
        paths: VaultPaths::new(dir.path()),
    };
    let first = ports_for(&slot, open(&key)).expect("ports");
    let again = ports_for(&slot, open(&key)).expect("ports");
    assert!(Arc::ptr_eq(&first, &again), "one set per open vault");

    let mut changed = key.clone();
    changed.settings.permitted_sources = vec!["https://example.org".into()];
    let rebuilt = ports_for(&slot, open(&changed)).expect("ports");
    assert!(!Arc::ptr_eq(&first, &rebuilt), "new settings, new ports");
}

#[test]
fn every_answer_marks_the_conversation_as_having_seen_foreign_content() {
    // Quotes are information from a source (haex-brain knowledge-access rule 1).
    for scope in KNOWLEDGE_SCOPES {
        assert!(crate::agent_memory::foreign::is_foreign(
            "action",
            Some(scope),
            "brain_ask",
            false,
            "{}"
        ));
    }
}
