//! The host side of the test rig (plan.md, research R11): a host with its store in a temporary
//! directory, a clock the test moves, an in-memory relay, the test seal, a fake agent launcher and
//! controller identities that can send commands. Later slices add the controller side and the
//! randomised runs on top of it.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use tempfile::TempDir;

use super::fake_agent::{FakeLauncher, Script};
use super::manual_clock::ManualClock;
use super::memory_relay::InMemoryRelay;
use super::test_seal::TestSeal;
use crate::agent_host::host::commands::{Intake, Received};
use crate::agent_host::host::config::HostConfig;
use crate::agent_host::host::store::Store;
use crate::agent_host::protocol::envelope::{Envelope, MessageType};
use crate::agent_host::protocol::limits::DEFAULT_SKEW_TOLERANCE_MS;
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
        let intake = Intake::new(
            Arc::clone(&store),
            Arc::new(TestSeal::new(host_key)),
            clock.clock(),
            config,
        )
        .expect("the intake starts");
        Self {
            relay: Arc::new(InMemoryRelay::new(clock.clock(), 0)),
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
