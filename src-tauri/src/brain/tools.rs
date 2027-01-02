//! The knowledge base as actions of haex-vault's agents (haex-brain T068 and T132, its
//! `contracts/chat-tools.md`): native actions of the catalog (`src/lib/actions/brainActions.ts`)
//! that call `brain-kb` and answer with its JSON views. They decide nothing themselves.
//!
//! - Who calls: for the built-in agent the read and propose actions run as the assistant,
//!   attributed to the model of the running turn; `brain_add_page`, `brain_decide`, `brain_rate_source` and `brain_keep_full_copy`
//!   are the user's decisions, run as the user and only after the user approved the call; Plan mode
//!   blocks these changes ([`NativeExecutor::always_asking_action_ids`], contract rule 2). Agents over
//!   haex-vault's MCP server get the read and propose actions of their profile and run as
//!   themselves, never the user's decisions ([`caller`], haex-brain T132).
//! - Fetching: the brain's permitted sources and, in front of them, the profile's browser rights
//!   ([`grant`], host-ports rule 3).
//! - The model: `brain_propose` of the built-in agent asks the model of the running turn for help
//!   ([`super::model_port`]), and only when the profile also lets it read the knowledge base, since
//!   the question about conflicts shows it claims of others.
//! - Ports: one set per open vault, kept here with the per-host rate limit of its fetch port and
//!   built again when the vault, the device or the knowledge-base settings change. Closing the vault
//!   ends the process (spec 013), which drops them. They are built and used off the async runtime,
//!   since the fetch port is a blocking client.
//! - Permanent removal is no action here (haex-brain T068a).

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use brain_core::actor::Actor;
use brain_core::error::PortError;
use brain_core::model_identity::ModelIdentity;
use brain_core::settings::Settings;
use brain_kb::{Env, KbError};
use brain_run::ports::ModelPort;
use brain_sources::archive::SourcesError;
use brain_store::db::{CrdtTransaction, Reader, Transactions};
use brain_store::StoreError;
use futures::future::BoxFuture;
use haex_crdt::Error as CrdtError;
use serde_json::Value;
use tauri::{AppHandle, Manager};
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::model_port::TurnModelPort;
use super::ports::Ports;
use super::settings;
use crate::agent_profiles::local::{builtin_subject, rights_for};
use crate::agent_profiles::Subject;
use crate::chat::tools::agent_task;
use crate::chat::tools::native_action::{NativeCall, NativeError, NativeExecutor, NativeReply};
use crate::chat::tools::turn_model;
use crate::device::commands::resolve_vault_device_uuid;
use crate::error::HaexError;
use crate::files::access::Locality;
use crate::instances::paths::vault_paths;
use crate::instances::vault_paths::VaultPaths;
use crate::mcp_server::grants::{BrowserRights, OperateLevel, Rights};
use crate::state::AppState;
use crate::storage::models::{get_model, IntegrityStatus};
use crate::vault_gate::VaultDb;

#[derive(Debug, thiserror::Error)]
#[error("knowledge action cancelled before its write committed")]
struct ActionCancelled;

/// Keeps cancellation at the transaction boundary: a blocking brain operation may finish its
/// current read or fetch, but a write whose caller has stopped is rolled back.
struct CancellableDb<'a> {
    db: &'a VaultDb,
    cancel: CancellationToken,
}

impl Transactions for CancellableDb<'_> {
    fn read<R, E>(&self, f: impl FnOnce(&mut Reader<'_, '_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static,
    {
        Transactions::read(self.db, f)
    }

    fn write<R, E>(&self, f: impl FnOnce(&mut CrdtTransaction<'_>) -> Result<R, E>) -> Result<R, E>
    where
        E: From<StoreError> + std::error::Error + Send + Sync + 'static,
    {
        Transactions::write(self.db, |tx| {
            if self.cancel.is_cancelled() {
                return Err(cancelled_error());
            }
            let value = f(tx)?;
            if self.cancel.is_cancelled() {
                return Err(cancelled_error());
            }
            Ok(value)
        })
    }
}

fn cancelled_error<E: From<StoreError>>() -> E {
    StoreError::Crdt(CrdtError::consumer(ActionCancelled)).into()
}

mod caller;
mod grant;
mod input;
pub(super) mod ops;

pub use caller::AGENT_ACTION_IDS;
pub use grant::granted;
use grant::GrantedPermit;

use crate::locks::lock_or_recover;

#[cfg(test)]
pub(crate) mod test_world;
#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
#[cfg(test)]
mod turn_tests;

pub const ASK: &str = "brain.ask";
pub const SEARCH: &str = "brain.search";
pub const WHERE_FROM: &str = "brain.where.from";
pub const VERIFY: &str = "brain.verify";
pub const DISAGREEMENTS: &str = "brain.disagreements";
pub const VIEWPOINTS: &str = "brain.viewpoints";
pub const PROPOSE: &str = "brain.propose";
pub const PROPOSALS: &str = "brain.proposals";
pub const ADD_PAGE: &str = "brain.add.page";
pub const DECIDE: &str = "brain.decide";
pub const RATE_SOURCE: &str = "brain.rate.source";
pub const KEEP_FULL_COPY: &str = "brain.keep.full.copy";

/// Written out, so `scripts/check-agent-actions.ts` reads them against the catalog.
pub const BRAIN_ACTION_IDS: &[&str] = &[
    "brain.ask",
    "brain.search",
    "brain.where.from",
    "brain.verify",
    "brain.disagreements",
    "brain.viewpoints",
    "brain.propose",
    "brain.proposals",
    "brain.add.page",
    "brain.decide",
    "brain.rate.source",
    "brain.keep.full.copy",
];
/// The actions of the scope `knowledge.read`.
pub const READ_ACTION_IDS: &[&str] = &[
    "brain.ask",
    "brain.search",
    "brain.where.from",
    "brain.verify",
    "brain.disagreements",
    "brain.viewpoints",
];
/// The actions of the scope `knowledge.propose`.
pub const PROPOSE_ACTION_IDS: &[&str] = &["brain.propose", "brain.proposals"];
/// The actions of the scope `knowledge.user`: the user's decisions, asked for every call.
pub const USER_ACTION_IDS: &[&str] = &[
    "brain.add.page",
    "brain.decide",
    "brain.rate.source",
    "brain.keep.full.copy",
];

pub const KNOWLEDGE_READ_SCOPE: &str = "knowledge.read";
pub const KNOWLEDGE_PROPOSE_SCOPE: &str = "knowledge.propose";
pub const KNOWLEDGE_USER_SCOPE: &str = "knowledge.user";
pub const KNOWLEDGE_SCOPES: [&str; 3] = [
    KNOWLEDGE_READ_SCOPE,
    KNOWLEDGE_PROPOSE_SCOPE,
    KNOWLEDGE_USER_SCOPE,
];

/// What decides whether the ports of the open vault can be used again.
#[derive(Debug, Clone, PartialEq)]
pub struct PortsKey {
    pub vault: String,
    pub device: Uuid,
    pub settings: Settings,
}

/// The open vault as the ports need it, read on the async runtime.
pub struct OpenVault {
    pub key: PortsKey,
    pub paths: VaultPaths,
}

/// What the executor needs of the app.
pub trait BrainEnv: Send + Sync {
    fn database(&self) -> Result<VaultDb, HaexError>;
    fn open_vault<'a>(&'a self, db: &'a VaultDb) -> BoxFuture<'a, Result<OpenVault, HaexError>>;
}

struct Cached {
    key: PortsKey,
    ports: Ports,
}

pub struct BrainActions<E> {
    env: E,
    ports: Arc<Mutex<Option<Arc<Cached>>>>,
}

impl<E: BrainEnv> BrainActions<E> {
    pub fn new(env: E) -> Self {
        Self {
            env,
            ports: Arc::default(),
        }
    }
}

fn internal(error: impl std::fmt::Display) -> NativeError {
    NativeError::new("internal", error.to_string())
}

/// The ports of `open`, the kept ones when they still fit. Blocks; a replaced set is dropped here,
/// off the async runtime, unless a running call still holds it.
fn ports_for(
    slot: &Mutex<Option<Arc<Cached>>>,
    open: OpenVault,
) -> Result<Arc<Cached>, NativeError> {
    let mut slot = lock_or_recover(slot);
    if let Some(cached) = slot.as_ref().filter(|cached| cached.key == open.key) {
        return Ok(Arc::clone(cached));
    }
    let key = open.key;
    let ports =
        Ports::new(&open.paths, &key.vault, key.settings.clone(), key.device).map_err(internal)?;
    let cached = Arc::new(Cached { key, ports });
    drop(slot.replace(Arc::clone(&cached)));
    Ok(cached)
}

/// The model of the running turn: its name and its model id, and for a local model the fingerprint
/// of its file, so that other weights under the same id are another model.
async fn turn_identity(db: &VaultDb) -> Result<ModelIdentity, NativeError> {
    let task = agent_task::current()
        .ok_or_else(|| internal("the knowledge base is used only within a turn of the chat"))?;
    let model_id = match &task.subject {
        Some(Subject::Model(id)) => id.clone(),
        _ => task.model.clone(),
    };
    let weights = if task.locality == Locality::Local {
        let id = model_id.clone();
        let row = db
            .read(move |q| get_model(q, &id))
            .await
            .map_err(internal)?;
        // The user accepted a file that does not match the stored fingerprint: it names other weights.
        row.filter(|row| row.integrity_status != IntegrityStatus::Untrusted)
            .and_then(|row| row.file_sha256)
    } else {
        None
    };
    ModelIdentity::new(&task.model, &model_id, &weights.unwrap_or_default(), "").map_err(internal)
}

/// What a failed operation tells the model.
fn refused(error: KbError, browser: Option<&BrowserRights>) -> NativeError {
    match error {
        KbError::NotAllowed { .. } => NativeError::new("not_allowed", error.to_string()),
        KbError::Invalid(message) => NativeError::invalid_input(None, message),
        KbError::Store(StoreError::NotFound { .. } | StoreError::Removed { .. }) => {
            NativeError::new("not_found", error.to_string())
        }
        KbError::Sources(SourcesError::Port(PortError::NotPermitted { locator }))
            if !granted(browser, &locator) =>
        {
            NativeError::new(
                "not_allowed",
                format!(
                    "The agent profile that applies does not give the website of {locator} in its \
                     browser rights, so the knowledge base cannot fetch it. The agent profile has \
                     to allow it."
                ),
            )
        }
        KbError::Sources(SourcesError::Port(PortError::NotPermitted { locator })) => {
            NativeError::new(
                "source_not_permitted",
                format!(
                    "The knowledge base does not permit fetching {locator}. The user can permit the \
                     source in the knowledge-base settings."
                ),
            )
        }
        KbError::ChangedWhileFetching { .. } => {
            NativeError::new("changed_while_fetching", error.to_string())
        }
        other => NativeError::new("failed", other.to_string()),
    }
}

impl<E: BrainEnv> BrainActions<E> {
    /// The rights snapshot of the turn's model: one profile read supplies both the action scope
    /// and browser grant, so a profile swap cannot combine authority from two different states.
    async fn profile_rights(db: &VaultDb) -> Rights {
        let subject = builtin_subject();
        match db.read(move |q| rights_for(q, subject.as_ref())).await {
            Ok(rights) => rights,
            Err(error) => {
                log::warn!("knowledge base: could not read the agent profile: {error}");
                Rights::default()
            }
        }
    }
}

fn profile_allows_scope(rights: &Rights, scope: &str, write: bool) -> bool {
    match rights.operate.get(scope) {
        Some(OperateLevel::Write) => true,
        Some(OperateLevel::Read) => !write,
        None => false,
    }
}

/// The model of the running turn as the helper of an intake. A profile that may only propose gets
/// none: the question about conflicts shows the model claims it may not read.
fn intake_model(
    rights: &Rights,
    identity: ModelIdentity,
    cancel: &CancellationToken,
) -> Option<TurnModelPort> {
    let model = turn_model::current()?;
    profile_allows_scope(rights, KNOWLEDGE_READ_SCOPE, false).then(|| TurnModelPort {
        model,
        identity,
        runtime: Handle::current(),
        cancel: cancel.clone(),
    })
}

#[async_trait]
impl<E: BrainEnv + 'static> NativeExecutor for BrainActions<E> {
    fn action_ids(&self) -> &'static [&'static str] {
        BRAIN_ACTION_IDS
    }

    fn always_asking_action_ids(&self) -> &'static [&'static str] {
        USER_ACTION_IDS
    }

    fn serves_external_agents(&self) -> bool {
        true
    }

    fn external_action_ids(&self) -> &'static [&'static str] {
        AGENT_ACTION_IDS
    }

    async fn run(
        &self,
        action_id: &str,
        input: Value,
        call: &NativeCall,
        cancel: &CancellationToken,
    ) -> Result<NativeReply, NativeError> {
        let agent = caller::agent_of(call, action_id)?;
        let op = ops::parse_op(action_id, input).unwrap_or_else(|| {
            Err(NativeError::new(
                "unknown_action",
                format!("{action_id} is no action of the knowledge base"),
            ))
        })?;
        let db = self.env.database().map_err(internal)?;
        let open = self.env.open_vault(&db).await.map_err(internal)?;
        let rights = match agent {
            Some(agent) => caller::agent_rights(&db, open.key.device, agent).await,
            None => Self::profile_rights(&db).await,
        };
        let (scope, write) = op.required_profile_scope();
        if !profile_allows_scope(&rights, scope, write) {
            return Err(NativeError::new(
                "not_allowed",
                "the agent profile no longer permits this knowledge action",
            ));
        }
        let may_record = profile_allows_scope(&rights, scope, true);
        let browser = if op.may_fetch() {
            rights.browser.clone()
        } else {
            None
        };
        // Only the built-in agent's proposal gets the help of the model of its turn.
        let identity = if agent.is_some() || USER_ACTION_IDS.contains(&action_id) {
            None
        } else {
            Some(turn_identity(&db).await?)
        };
        let actor = match (agent, &identity) {
            (Some(agent), _) => caller::agent_actor(agent, &rights, action_id)?,
            (None, Some(identity)) => Actor::Assistant {
                model_identity_id: identity.id(),
            },
            (None, None) => Actor::User,
        };
        let model = identity
            .filter(|_| matches!(op, ops::Op::Propose(_)))
            .and_then(|identity| intake_model(&rights, identity, cancel));
        let reads = profile_allows_scope(&rights, KNOWLEDGE_READ_SCOPE, false);
        let slot = Arc::clone(&self.ports);
        let cancel = cancel.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            if cancel.is_cancelled() {
                return Err(NativeError::new("cancelled", "knowledge action cancelled"));
            }
            let cached = ports_for(&slot, open)?;
            let base = cached.ports.env();
            let permit = GrantedPermit {
                may_record,
                permit: base.permit,
                browser: browser.as_ref(),
            };
            let env = Env {
                permit: &permit,
                ..base
            };
            let cancellable = CancellableDb { db: &db, cancel };
            let model = model.as_ref().map(|port| port as &dyn ModelPort);
            ops::run(&cancellable, &env, &actor, model, reads, op)
                .map_err(|error| refused(error, browser.as_ref()))
        })
        .await
        .map_err(internal)??;
        Ok(result.into())
    }
}

/// The app as the executor's environment.
pub struct TauriBrainEnv {
    app: AppHandle,
}

impl TauriBrainEnv {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl BrainEnv for TauriBrainEnv {
    fn database(&self) -> Result<VaultDb, HaexError> {
        self.app.state::<AppState>().database()
    }

    fn open_vault<'a>(&'a self, db: &'a VaultDb) -> BoxFuture<'a, Result<OpenVault, HaexError>> {
        Box::pin(async move {
            let vault = self
                .app
                .state::<AppState>()
                .active_name()?
                .ok_or(HaexError::VaultClosed)?;
            let device = resolve_vault_device_uuid(&self.app, db).await?;
            let settings = settings::load(db).await?;
            Ok(OpenVault {
                key: PortsKey {
                    vault,
                    device,
                    settings,
                },
                paths: vault_paths(&self.app)?,
            })
        })
    }
}
