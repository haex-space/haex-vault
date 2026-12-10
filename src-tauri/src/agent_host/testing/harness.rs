//! The host side of the test rig (plan.md, research R11): a host with its store in a temporary
//! directory, a clock the test moves, an in-memory relay, the test seal, a fake agent launcher and
//! controller identities that can send commands. Later slices add the controller side and the
//! randomised runs on top of it.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::{Mutex as AsyncMutex, Notify};

use super::fake_agent::{FakeLauncher, Script};
use super::manual_clock::ManualClock;
use super::memory_blobs::InMemoryBlobStore;
use super::memory_relay::InMemoryRelay;
use super::test_seal::TestSeal;
use crate::agent_host::host::agent::{AgentLauncher, StartSpec};
use crate::agent_host::host::blobs::{BlobStore, Blobs};
use crate::agent_host::host::commands::{Intake, Received};
use crate::agent_host::host::config::HostConfig;
use crate::agent_host::host::outbox::{Outbox, Pass};
use crate::agent_host::host::sessions::{NewSession, Origin, Sessions};
use crate::agent_host::host::store::{Store, StoreError};
use crate::agent_host::host::{handlers_read, handlers_write, outputs};
use crate::agent_host::protocol::envelope::{Envelope, MessageType};
use crate::agent_host::protocol::limits::DEFAULT_SKEW_TOLERANCE_MS;
use crate::agent_host::protocol::relay::{Relay, Subscription};
use crate::agent_host::protocol::seal::{PeerKey, Seal};

/// Where the clock of every rig starts: a time well after the epoch, so that going back stays
/// positive.
pub(crate) const START_MS: i64 = 1_800_000_000_000;
/// The project identity the rig's host knows.
pub(crate) const PROJECT: &str = "git:example.org/team/project";
/// How long the commands the rig builds are valid.
const COMMAND_VALIDITY_MS: i64 = 60_000;

/// A controller the host accepts: its key and the seal it uses to talk to the host.
pub(crate) struct Controller {
    pub(crate) key: PeerKey,
    seal: TestSeal,
}

pub(crate) struct HostHarness {
    _dir: TempDir,
    pub(crate) store: Arc<Store>,
    pub(crate) clock: ManualClock,
    pub(crate) relay: Arc<InMemoryRelay>,
    pub(crate) launcher: Arc<FakeLauncher>,
    pub(crate) intake: Intake,
    pub(crate) sessions: Sessions,
    pub(crate) outbox: Arc<Outbox>,
    /// The blob server, which outlives a restart of the host, and the host's uploads to it.
    pub(crate) blob_server: Arc<InMemoryBlobStore>,
    pub(crate) blobs: Arc<Blobs>,
    /// What the host reads from the relay: the commands of its controllers.
    host_subscription: AsyncMutex<Option<Subscription>>,
    pub(crate) host_key: PeerKey,
    pub(crate) controllers: Vec<Controller>,
    pub(crate) project_dir: PathBuf,
    skew_tolerance_ms: i64,
    /// Where the host's subscription to the relay starts: 0, or the time of a restart.
    subscribe_since_ms: i64,
}

/// Memory-backed `/dev/shm` where there is one: the store's flushes cost no disk; same code.
fn scratch_root() -> std::path::PathBuf {
    let shm = std::path::Path::new("/dev/shm");
    Some(shm)
        .filter(|p| p.is_dir())
        .map_or_else(std::env::temp_dir, std::path::Path::to_path_buf)
}

impl HostHarness {
    /// A host that accepts `controllers` controllers (keys `[1; 32]`, `[2; 32]`, ...), starts the
    /// given scripts in order and holds at most `max_sessions` sessions at once.
    pub(crate) fn new(
        scripts: impl IntoIterator<Item = Script>,
        controllers: u8,
        max_sessions: usize,
    ) -> Self {
        Self::with_tolerance(
            scripts,
            controllers,
            max_sessions,
            DEFAULT_SKEW_TOLERANCE_MS,
        )
    }

    /// The same with a store created with the skew tolerance `skew_tolerance_ms`.
    pub(crate) fn with_tolerance(
        scripts: impl IntoIterator<Item = Script>,
        controllers: u8,
        max_sessions: usize,
        skew_tolerance_ms: i64,
    ) -> Self {
        Self::build(scripts, controllers, max_sessions, skew_tolerance_ms, 0)
    }

    /// A host like [`Self::new`] whose relay draws its faults from `seed` (the randomised runs).
    pub(crate) fn seeded(
        scripts: impl IntoIterator<Item = Script>,
        controllers: u8,
        max_sessions: usize,
        seed: u64,
    ) -> Self {
        Self::build(
            scripts,
            controllers,
            max_sessions,
            DEFAULT_SKEW_TOLERANCE_MS,
            seed,
        )
    }

    fn build(
        scripts: impl IntoIterator<Item = Script>,
        controllers: u8,
        max_sessions: usize,
        skew_tolerance_ms: i64,
        relay_seed: u64,
    ) -> Self {
        let dir = TempDir::new_in(scratch_root()).expect("a temporary directory");
        let project_dir = dir.path().join("project");
        let clock = ManualClock::new(START_MS);
        let controllers: Vec<PeerKey> = (1..=controllers).map(|n| PeerKey([n; 32])).collect();
        let config = controllers.iter().fold(
            HostConfig::new(max_sessions).with_project(PROJECT, project_dir),
            |config, key| config.accept_controller(*key),
        );
        let relay = Arc::new(InMemoryRelay::new(clock.clock(), relay_seed));
        Self::open(
            dir,
            clock,
            relay,
            InMemoryBlobStore::new(),
            &controllers,
            config,
            skew_tolerance_ms,
            scripts,
        )
    }

    /// The host as it opens its store: it recovers what an earlier run left (T049).
    #[allow(clippy::too_many_arguments)]
    fn open(
        dir: TempDir,
        clock: ManualClock,
        relay: Arc<InMemoryRelay>,
        blob_server: Arc<InMemoryBlobStore>,
        controllers: &[PeerKey],
        config: HostConfig,
        skew_tolerance_ms: i64,
        scripts: impl IntoIterator<Item = Script>,
    ) -> Self {
        let project_dir = dir.path().join("project");
        let store = Arc::new(
            Store::open(&dir.path().join("host.db"), skew_tolerance_ms).expect("the store opens"),
        );
        let host_key = PeerKey([0xA0; 32]);
        let controllers: Vec<Controller> = controllers
            .iter()
            .map(|key| Controller {
                key: *key,
                seal: TestSeal::new(*key),
            })
            .collect();
        let seal: Arc<dyn Seal> = Arc::new(TestSeal::new(host_key));
        let mut intake = Intake::new(
            Arc::clone(&store),
            Arc::clone(&seal),
            clock.clock(),
            config.clone(),
        )
        .expect("the intake starts");
        let wake = Arc::new(Notify::new());
        let blobs = Blobs::new(
            Arc::clone(&store),
            Arc::clone(&seal),
            Arc::clone(&blob_server) as Arc<dyn BlobStore>,
            Arc::clone(&wake),
        );
        let sessions = Sessions::new(
            Arc::clone(&store),
            seal,
            clock.clock(),
            config,
            Arc::clone(&wake),
        );
        sessions.recover().expect("the host recovers");
        let launcher = Arc::new(FakeLauncher::new(scripts));
        handlers_read::register(&mut intake);
        outputs::register(&mut intake, Arc::clone(&blobs));
        handlers_write::register(
            &mut intake,
            sessions.clone(),
            Arc::clone(&launcher) as Arc<dyn AgentLauncher>,
        );
        let outbox = Arc::new(Outbox::new(
            Arc::clone(&store),
            Arc::clone(&relay) as Arc<dyn Relay>,
            clock.clock(),
            wake,
        ));
        Self {
            relay,
            blob_server,
            blobs,
            sessions,
            outbox,
            host_subscription: AsyncMutex::new(None),
            subscribe_since_ms: 0,
            launcher,
            _dir: dir,
            store,
            clock,
            intake,
            host_key,
            controllers,
            project_dir,
            skew_tolerance_ms,
        }
    }

    /// The host process dies and a new one opens the same store, with the same relay, clock and
    /// controllers, and agents that start from `scripts`. Nothing of the old process delivers or
    /// writes after this (it shuts down), and its agents cannot be reattached. The new host reads the relay
    /// from the time of the restart.
    pub(crate) fn restart(self, scripts: impl IntoIterator<Item = Script>) -> Self {
        self.sessions.shutdown();
        let keys: Vec<PeerKey> = self.controllers.iter().map(|c| c.key).collect();
        let config = self.sessions.config().clone();
        let mut host = Self::open(
            self._dir,
            self.clock,
            self.relay,
            self.blob_server,
            &keys,
            config,
            self.skew_tolerance_ms,
            scripts,
        );
        host.subscribe_since_ms = host.clock.now();
        host
    }

    /// Starts the next scripted fake agent as a session titled `title` and returns its id and the
    /// task that reads it; the task ends when the agent finishes or crashes.
    pub(crate) async fn start_session(&self, title: &str) -> (String, tokio::task::JoinHandle<()>) {
        let agent = self
            .launcher
            .start(StartSpec {
                project_dir: self.project_dir.clone(),
                agent: "fake".to_owned(),
                prompt: String::new(),
                worktree: false,
            })
            .await
            .expect("the fake agent starts");
        let id = self
            .sessions
            .create(NewSession {
                title: title.to_owned(),
                agent: "fake".to_owned(),
                project: PROJECT.to_owned(),
                branch: None,
                origin: Origin::Host,
                level: 1,
                parent_id: None,
            })
            .expect("the session is created");
        let task = self.sessions.spawn(id.clone(), agent);
        (id, task)
    }

    /// Creates a session titled `title` with no agent behind it; its id.
    pub(crate) fn create_session(&self, title: &str) -> String {
        self.sessions
            .create(NewSession {
                title: title.to_owned(),
                agent: "fake".to_owned(),
                project: PROJECT.to_owned(),
                branch: None,
                origin: Origin::Host,
                level: 1,
                parent_id: None,
            })
            .expect("the session is created")
    }

    /// Moves the manual clock and tokio's paused time by the same amount, so that what waits on
    /// either (an expiry, a back-off) sees the same time.
    pub(crate) async fn advance(&self, ms: i64) {
        self.clock.advance(ms);
        tokio::time::advance(std::time::Duration::from_millis(
            u64::try_from(ms).expect("time moves forward"),
        ))
        .await;
    }

    /// Deletes the output files that are due, as the host's tick does; how many.
    pub(crate) async fn sweep_blobs(&self) -> usize {
        self.blobs.sweep().await.expect("the store works")
    }

    /// The host's tick in the order of data-model.md: the probe with the held refusals and the
    /// pruning, the held error transitions, the held upload results, then the deletion of files;
    /// how many files it deleted. An error: the store still cannot be written.
    pub(crate) async fn tick(&self) -> Result<usize, StoreError> {
        self.intake.tick()?;
        self.sessions.retry_held()?;
        self.blobs.retry_held()?;
        self.blobs.sweep().await
    }

    /// Reads what the relay holds for the host and gives every message to the intake; the number of
    /// messages it took.
    pub(crate) async fn pump_host(&self) -> usize {
        let mut guard = self.host_subscription.lock().await;
        if guard.is_none() {
            *guard = Some(
                self.relay
                    .subscribe(&self.host_key, self.subscribe_since_ms)
                    .await
                    .expect("the relay is up"),
            );
        }
        let subscription = guard.as_mut().expect("subscribed above");
        let mut taken = 0;
        while let Some(delivered) = subscription.try_next() {
            self.intake
                .receive(&delivered.sealed)
                .expect("the store works");
            taken += 1;
        }
        taken
    }

    /// Runs the host's side of the network until nothing is left to move: the outbox hands what is
    /// due to the relay, the host reads the commands that arrived and answers them.
    pub(crate) async fn deliver(&self) -> Pass {
        let mut total = Pass::default();
        for _ in 0..50 {
            let pass = self.outbox.pass().await.expect("the store works");
            let taken = self.pump_host().await;
            total.published += pass.published;
            total.retried += pass.retried;
            total.expired += pass.expired;
            if pass == Pass::default() && taken == 0 {
                break;
            }
        }
        total
    }

    /// Whether the outbox holds nothing that is due now.
    pub(crate) fn outbox_idle(&self) -> bool {
        self.store
            .outbox_due(self.clock.now(), 1)
            .expect("the outbox")
            .is_empty()
    }

    /// A command envelope valid now, in the stream of the controller.
    pub(crate) fn command(
        &self,
        kind: MessageType,
        session: Option<&str>,
        body: Value,
    ) -> Envelope {
        let now = self.clock.now();
        Envelope::new(session, 1, kind, now, now + COMMAND_VALIDITY_MS, body)
    }

    /// Sends `envelope` to the host as controller number `index` and returns what the intake did.
    pub(crate) fn send_from(&self, index: usize, envelope: &Envelope) -> Received {
        let controller = &self.controllers[index];
        let sealed = controller
            .seal
            .seal(
                &self.host_key,
                &envelope.to_bytes().expect("the envelope fits"),
                self.clock.now(),
            )
            .expect("the seal fits");
        self.intake.receive(&sealed).expect("the store works")
    }

    /// Builds a command from the clock and sends it as controller number `index`.
    pub(crate) fn send_command(
        &self,
        index: usize,
        kind: MessageType,
        session: Option<&str>,
        body: Value,
    ) -> Received {
        self.send_from(index, &self.command(kind, session, body))
    }

    /// The results the host sealed to controller number `index`, opened as that controller.
    pub(crate) fn results_for(&self, index: usize) -> Vec<Envelope> {
        let controller = &self.controllers[index];
        self.store
            .outbox_due(i64::MAX, u32::MAX)
            .expect("the outbox")
            .into_iter()
            .filter(|row| row.recipient == controller.key && row.session_id.is_empty())
            .map(|row| {
                let opened = controller
                    .seal
                    .open(&row.sealed)
                    .expect("opens for its recipient");
                Envelope::parse(&opened.plaintext).expect("an envelope")
            })
            .collect()
    }

    /// An intake over the same file opened anew, as after a restart of the host, with the
    /// commands that only read.
    pub(crate) fn reopened_intake(&self) -> Intake {
        let store = Arc::new(
            Store::open(
                &self._dir.path().join("host.db"),
                self.store.skew_tolerance_ms().expect("the tolerance"),
            )
            .expect("the store opens again"),
        );
        let mut intake = Intake::new(
            store,
            Arc::new(TestSeal::new(self.host_key)),
            self.clock.clock(),
            self.sessions.config().clone(),
        )
        .expect("the intake starts");
        handlers_read::register(&mut intake);
        intake
    }

    /// Seals `envelope` to the host as controller number `index`.
    pub(crate) fn seal_from(&self, index: usize, envelope: &Envelope) -> Vec<u8> {
        self.seal_bytes_from(index, &envelope.to_bytes().expect("the envelope fits"))
    }

    /// Seals any bytes to the host as controller number `index`.
    pub(crate) fn seal_bytes_from(&self, index: usize, plaintext: &[u8]) -> Vec<u8> {
        self.controllers[index]
            .seal
            .seal(&self.host_key, plaintext, self.clock.now())
            .expect("the seal fits")
    }

    /// The body of the last result sealed to controller number `index`.
    pub(crate) fn last_result(&self, index: usize) -> Value {
        self.results_for(index)
            .pop()
            .expect("a result was sealed")
            .body
    }

    /// Lets the tasks of the host and the fake agents run until they wait.
    pub(crate) async fn settle(&self) {
        for _ in 0..4 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    /// Starts a session with a `start` command of controller number `index` and waits until its
    /// agent runs; the id of the session.
    pub(crate) async fn start_by_command(&self, index: usize, prompt: &str) -> String {
        let body = serde_json::json!({
            "project": PROJECT, "agent": "fake", "prompt": prompt, "worktree": false,
        });
        self.send_command(index, MessageType::Start, None, body);
        let result = self.last_result(index);
        assert_eq!(result["outcome"], "accepted", "{result}");
        self.settle().await;
        result["data"]["session"]
            .as_str()
            .expect("the id of the session")
            .to_owned()
    }

    /// The outcome of each command of `kind` in the log, in order.
    pub(crate) fn log_outcomes(&self, kind: &str) -> Vec<String> {
        self.store
            .command_log()
            .expect("the log")
            .into_iter()
            .filter(|row| row.kind == kind)
            .map(|row| row.outcome)
            .collect()
    }
}

#[cfg(test)]
#[path = "harness_tests.rs"]
mod tests;
