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
use super::memory_relay::InMemoryRelay;
use super::test_seal::TestSeal;
use crate::agent_host::host::agent::{AgentLauncher, StartSpec};
use crate::agent_host::host::commands::{Intake, Received};
use crate::agent_host::host::config::HostConfig;
use crate::agent_host::host::handlers_read;
use crate::agent_host::host::outbox::{Outbox, Pass};
use crate::agent_host::host::sessions::{NewSession, Origin, Sessions};
use crate::agent_host::host::store::Store;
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
    /// What the host reads from the relay: the commands of its controllers.
    host_subscription: AsyncMutex<Option<Subscription>>,
    pub(crate) host_key: PeerKey,
    pub(crate) controllers: Vec<Controller>,
    pub(crate) project_dir: PathBuf,
}

impl HostHarness {
    /// A host that accepts `controllers` controllers (keys `[1; 32]`, `[2; 32]`, ...), starts the
    /// given scripts in order and holds at most `max_sessions` sessions at once.
    pub(crate) fn new(
        scripts: impl IntoIterator<Item = Script>,
        controllers: u8,
        max_sessions: usize,
    ) -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        let project_dir = dir.path().join("project");
        let clock = ManualClock::new(START_MS);
        let store = Arc::new(
            Store::open(&dir.path().join("host.db"), DEFAULT_SKEW_TOLERANCE_MS)
                .expect("the store opens"),
        );
        let host_key = PeerKey([0xA0; 32]);
        let controllers: Vec<Controller> = (1..=controllers)
            .map(|n| Controller {
                key: PeerKey([n; 32]),
                seal: TestSeal::new(PeerKey([n; 32])),
            })
            .collect();
        let config = controllers.iter().fold(
            HostConfig::new(max_sessions).with_project(PROJECT, project_dir.clone()),
            |config, controller| config.accept_controller(controller.key),
        );
        let seal: Arc<dyn Seal> = Arc::new(TestSeal::new(host_key));
        let mut intake = Intake::new(
            Arc::clone(&store),
            Arc::clone(&seal),
            clock.clock(),
            config.clone(),
        )
        .expect("the intake starts");
        handlers_read::register(&mut intake);
        let wake = Arc::new(Notify::new());
        let sessions = Sessions::new(
            Arc::clone(&store),
            seal,
            clock.clock(),
            config,
            Arc::clone(&wake),
        );
        let relay = Arc::new(InMemoryRelay::new(clock.clock(), 0));
        let outbox = Arc::new(Outbox::new(
            Arc::clone(&store),
            Arc::clone(&relay) as Arc<dyn Relay>,
            clock.clock(),
            wake,
        ));
        Self {
            relay,
            sessions,
            outbox,
            host_subscription: AsyncMutex::new(None),
            launcher: Arc::new(FakeLauncher::new(scripts)),
            _dir: dir,
            store,
            clock,
            intake,
            host_key,
            controllers,
            project_dir,
        }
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

    /// Moves the manual clock and tokio's paused time by the same amount, so that what waits on
    /// either (an expiry, a back-off) sees the same time.
    pub(crate) async fn advance(&self, ms: i64) {
        self.clock.advance(ms);
        tokio::time::advance(std::time::Duration::from_millis(
            u64::try_from(ms).expect("time moves forward"),
        ))
        .await;
    }

    /// Reads what the relay holds for the host and gives every message to the intake; the number of
    /// messages it took.
    pub(crate) async fn pump_host(&self) -> usize {
        let mut guard = self.host_subscription.lock().await;
        if guard.is_none() {
            *guard = Some(
                self.relay
                    .subscribe(&self.host_key, 0)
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
}

#[cfg(test)]
#[path = "harness_tests.rs"]
mod tests;
