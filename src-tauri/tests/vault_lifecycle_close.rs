//! The close protocol without a window (spec 013 US1, FR-001 to FR-009, SC-002).
//!
//! Phase 1 (`begin_close`) is synchronous and cannot fail; phase 2 (`finish_close`) drains the
//! work, drops the database and asks for the end of the process. The effects that touch the outside
//! world are recorded instead of performed, so each ordering claim can be checked.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use haex_crdt::{Database, DatabaseConfig, SqlCipherKey, TestSigner};
use tauri::http::HeaderMap;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tokio_util::sync::CancellationToken;

use haex_lib::adapters::types::{AdapterStream, ChatRequest};
use haex_lib::adapters::{AdapterError, ProviderAdapter, ProviderModel};
use haex_lib::chat::session::{ActiveSession, ChatState};
use haex_lib::identity::{haex_migration_source, installation_id_path, HaexBootstrap};
use haex_lib::instances::close::{begin_close, finish_close, CloseContext, CloseTimings};
use haex_lib::storage::providers::ProviderKind;
use haex_lib::vault_gate::{CloseEffects, ClosePolicy, DrainOutcome, VaultDb, VaultGate};
use haex_lib::voice::VoiceState;
use haex_lib::{ActiveInstanceHandle, AppState};

#[path = "vault_lifecycle_close/close_phases.rs"]
mod close_phases;
#[path = "vault_lifecycle_close/database_and_gateway.rs"]
mod database_and_gateway;

const VAULT: &str = "vault-a";

/// Small deadlines with the production proportions, so the tests stay quick.
const TIMINGS: CloseTimings = CloseTimings {
    cooperative: Duration::from_millis(100),
    total: Duration::from_millis(300),
    grace: Duration::from_millis(100),
    // Nothing holds the connection's lock in these tests: the checkpoint ends in time, and a busy
    // test machine does not leave it running past the release.
    checkpoint: Duration::from_secs(10),
};

/// What the recorder saw at the moment an effect ran.
#[derive(Debug, Clone, Default)]
struct Probe {
    gate_closing: bool,
    gate_token_fired: bool,
    turn_token_fired: bool,
    /// Strong references to the database at that moment (0 once it is dropped).
    database_refs: usize,
}

/// Stands in for the window and the process: it records what the close asks for.
struct Recorder {
    events: Mutex<Vec<String>>,
    probes: Mutex<HashMap<&'static str, Probe>>,
    gate: VaultGate,
    turn_token: Mutex<Option<CancellationToken>>,
    database: Mutex<Option<Weak<Database>>>,
}

impl Recorder {
    fn new(gate: &VaultGate) -> Arc<Self> {
        Arc::new(Self {
            events: Mutex::new(Vec::new()),
            probes: Mutex::new(HashMap::new()),
            gate: gate.clone(),
            turn_token: Mutex::new(None),
            database: Mutex::new(None),
        })
    }

    fn record(&self, effect: &'static str, event: String) {
        let fired = |slot: &Mutex<Option<CancellationToken>>| {
            slot.lock()
                .unwrap()
                .as_ref()
                .is_some_and(CancellationToken::is_cancelled)
        };
        let probe = Probe {
            gate_closing: self.gate.is_closing(),
            gate_token_fired: self.gate.token().is_cancelled(),
            turn_token_fired: fired(&self.turn_token),
            database_refs: self
                .database
                .lock()
                .unwrap()
                .as_ref()
                .map_or(0, Weak::strong_count),
        };
        self.probes.lock().unwrap().insert(effect, probe);
        self.events.lock().unwrap().push(event);
    }

    fn events(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }

    fn probe(&self, effect: &str) -> Probe {
        self.probes
            .lock()
            .unwrap()
            .get(effect)
            .cloned()
            .unwrap_or_else(|| panic!("effect {effect} never ran"))
    }

    /// Waits for `event` to have been recorded.
    fn wait_for(&self, event: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.events().iter().any(|seen| seen == event) {
            assert!(Instant::now() < deadline, "{event} never happened");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl CloseEffects for Recorder {
    fn show_closing_page(&self) {
        self.record("page", "page".into());
    }

    fn announce_closed(&self, name: Option<String>) {
        self.record("announce", format!("announce:{}", name.unwrap_or_default()));
    }

    fn request_end(&self, policy: ClosePolicy) {
        self.record("end", format!("end:{policy:?}"));
    }

    fn force_end(&self, policy: ClosePolicy) {
        self.record("force", format!("force:{policy:?}"));
    }
}

fn open_database(dir: &std::path::Path) -> Database {
    Database::open(database_config(dir)).expect("vault open")
}

fn database_config(dir: &std::path::Path) -> DatabaseConfig {
    DatabaseConfig {
        path: dir.join("vault.db"),
        key: SqlCipherKey::new("vault-lifecycle-close"),
        create_if_missing: true,
        bootstrap: Arc::new(HaexBootstrap::new(installation_id_path(dir)).with_alias("test")),
        signature_provider: Arc::new(TestSigner::new(&uuid::Uuid::new_v4().to_string())),
        migration_source: haex_migration_source(),
        trigger_version: haex_crdt::DEFAULT_TRIGGER_VERSION,
        max_transaction_bytes: haex_crdt::MAX_CRDT_TRANSACTION_BYTES,
        max_value_bytes: haex_crdt::MAX_VALUE_BYTES,
        hold_limits: haex_crdt::HoldLimits::default(),
        hold_policy: std::sync::Arc::new(haex_crdt::NoHoldPolicy),
    }
}

/// A process with an active vault: the gate, the state and the recorder that stands in for the
/// window.
struct Session {
    gate: VaultGate,
    app_state: AppState,
    chat: ChatState,
    voice: VoiceState,
    recorder: Arc<Recorder>,
    _dir: tempfile::TempDir,
}

impl Session {
    fn active() -> Self {
        let session = Self::idle();
        let dir = session._dir.path();
        let database = Arc::new(open_database(dir));
        *session.recorder.database.lock().unwrap() = Some(Arc::downgrade(&database));
        session
            .app_state
            .install(
                ActiveInstanceHandle {
                    name: VAULT.into(),
                    database,
                },
                || Ok(()),
            )
            .expect("publish the vault, and move the gate Idle to Active with it");
        session
    }

    fn idle() -> Self {
        let gate = match tokio::runtime::Handle::try_current() {
            Ok(runtime) => VaultGate::with_runtime(runtime),
            Err(_) => VaultGate::new(),
        };
        let chat = ChatState::with_children(gate.children());
        let recorder = Recorder::new(&gate);
        Self {
            app_state: AppState::new(gate.clone()),
            gate,
            chat,
            voice: VoiceState::new(),
            recorder,
            _dir: tempfile::tempdir().expect("temp dir"),
        }
    }

    fn context(&self, policy: ClosePolicy) -> CloseContext<'_> {
        CloseContext::new(
            &self.gate,
            &self.app_state,
            &self.chat,
            &self.voice,
            self.recorder.clone(),
            policy,
            TIMINGS,
        )
    }
}

/// A plain thread holding `hold` until released, standing in for work that cannot be aborted.
fn hold_on_a_thread<T: Send + 'static>(hold: T) -> (mpsc::Sender<()>, std::thread::JoinHandle<()>) {
    let (release, released) = mpsc::channel::<()>();
    let thread = std::thread::spawn(move || {
        let _held = hold;
        let _ = released.recv();
    });
    (release, thread)
}

/// Whether the vault file holds the table `name`, read from a copy of that one file (no log beside it).
fn table_in_a_lone_copy(file: &std::path::Path, name: &str) -> bool {
    let copy_dir = tempfile::tempdir().expect("temp dir");
    std::fs::copy(file, copy_dir.path().join("vault.db")).expect("copy the vault file");
    let copy = Database::open(DatabaseConfig {
        create_if_missing: false,
        ..database_config(copy_dir.path())
    })
    .expect("the lone copy opens");
    #[allow(clippy::disallowed_methods)]
    copy.with_connection(|conn| {
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get::<_, i64>(0),
        )? > 0)
    })
    .expect("look the table up")
}

/// A loaded model whose adapter keeps a database handle, as a delegated CLI does for its tools.
struct AdapterHoldingTheDatabase {
    _database: VaultDb,
}

#[async_trait]
impl ProviderAdapter for AdapterHoldingTheDatabase {
    async fn list_models(&self) -> Result<Vec<ProviderModel>, AdapterError> {
        Ok(Vec::new())
    }

    async fn stream_chat(&self, _request: ChatRequest) -> Result<AdapterStream, AdapterError> {
        std::future::pending().await
    }
}

/// Set by the command below; a vault command must never run once the close has started.
static VAULT_COMMAND_RAN: AtomicBool = AtomicBool::new(false);

#[tauri::command]
async fn list_threads() -> &'static str {
    VAULT_COMMAND_RAN.store(true, Ordering::SeqCst);
    "vault data"
}
