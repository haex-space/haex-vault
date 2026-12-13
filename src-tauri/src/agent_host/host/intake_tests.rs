use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};
use tempfile::TempDir;

use super::{Call, Dropped, Handler, Intake, Received, Reply};
use crate::agent_host::host::config::HostConfig;
use crate::agent_host::host::store::{Store, StoreError, Tx};
use crate::agent_host::protocol::envelope::{
    Command, Envelope, MessageType, Outcome, ParseError, Reason,
};
use crate::agent_host::protocol::limits::{DEFAULT_SKEW_TOLERANCE_MS, DEFAULT_START_VALIDITY_MS};
use crate::agent_host::protocol::seal::{PeerKey, Seal};
use crate::agent_host::testing::manual_clock::ManualClock;
use crate::agent_host::testing::test_seal::TestSeal;

#[path = "intake_freshness_tests.rs"]
mod freshness;
#[path = "intake_records_tests.rs"]
mod records;
#[path = "intake_refusals_tests.rs"]
mod refusals;
#[path = "intake_results_tests.rs"]
mod results;
#[path = "intake_unlisted_tests.rs"]
mod unlisted;

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;
const START: i64 = 1_800_000_000_000;
const SESSION: &str = "11111111-1111-4111-8111-111111111111";

fn host_key() -> PeerKey {
    PeerKey([9; 32])
}

fn controller() -> PeerKey {
    PeerKey([1; 32])
}

fn stranger() -> PeerKey {
    PeerKey([7; 32])
}

/// Counts its calls, writes a log row so the test can see the effect, and answers as told.
struct Stub {
    calls: AtomicUsize,
    reply: fn() -> Reply,
    fail_first: bool,
}

impl Stub {
    fn answering(reply: fn() -> Reply) -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            reply,
            fail_first: false,
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Handler for Stub {
    fn handle(&self, tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError> {
        let call_number = self.calls.fetch_add(1, Ordering::SeqCst);
        // The effect of the command: one more event in the transcript.
        tx.append_event(
            call.session.unwrap_or("control"),
            "step",
            &json!({"effect": true}),
            call.now_ms,
            &[],
            &mut |_, _| Ok(Vec::new()),
        )?;
        if self.fail_first && call_number == 0 {
            return Err(StoreError::Corrupt("the handler failed"));
        }
        Ok((self.reply)())
    }
}

struct Rig {
    _dir: TempDir,
    store: Arc<Store>,
    clock: ManualClock,
    intake: Intake,
    stop: Arc<Stub>,
    controller_seal: TestSeal,
}

fn rig_with(stop: Arc<Stub>, config: HostConfig) -> Rig {
    let dir = TempDir::new().expect("temp dir");
    let store = Arc::new(
        Store::open(&dir.path().join("host.db"), DEFAULT_SKEW_TOLERANCE_MS).expect("store"),
    );
    let clock = ManualClock::new(START);
    let mut intake = Intake::new(
        Arc::clone(&store),
        Arc::new(TestSeal::new(host_key())),
        clock.clock(),
        config,
    )
    .expect("intake");
    intake.register(MessageType::Stop, stop.clone());
    intake.register(MessageType::Start, stop.clone());
    Rig {
        _dir: dir,
        store,
        clock,
        intake,
        stop,
        controller_seal: TestSeal::new(controller()),
    }
}

fn rig() -> Rig {
    rig_with(
        Stub::answering(|| Reply::Accepted(None)),
        HostConfig::new(3)
            .accept_controller(controller())
            .with_project("git:example.org/a/b", "/work/b"),
    )
}

impl Rig {
    fn envelope(&self, kind: MessageType, body: Value) -> Envelope {
        let now = self.clock.now();
        Envelope::new(Some(SESSION), 1, kind, now, now + MINUTE_MS, body)
    }

    fn seal_from(&self, from: &TestSeal, envelope: &Envelope) -> Vec<u8> {
        from.seal(
            &host_key(),
            &envelope.to_bytes().expect("bytes"),
            self.clock.now(),
        )
        .expect("seal")
    }

    fn send(&self, envelope: &Envelope) -> Received {
        let sealed = self.seal_from(&self.controller_seal, envelope);
        self.intake.receive(&sealed).expect("receive")
    }

    /// The results the host has sealed for `recipient`, opened by that recipient.
    fn results_for(&self, recipient: &PeerKey) -> Vec<Envelope> {
        let seal = TestSeal::new(*recipient);
        self.store
            .outbox_due(i64::MAX, 1000)
            .expect("outbox")
            .into_iter()
            .filter(|row| row.recipient == *recipient && row.session_id.is_empty())
            .map(|row| {
                let opened = seal.open(&row.sealed).expect("the recipient opens it");
                assert_eq!(opened.from, host_key(), "sealed by the host");
                Envelope::parse(&opened.plaintext).expect("an envelope")
            })
            .collect()
    }

    fn last_log(&self) -> (String, String, Option<String>) {
        let row = self.store.command_log().expect("log").pop().expect("a row");
        (row.kind, row.outcome, row.reason)
    }
}

fn refused(reason: Reason, seq: u64) -> Received {
    Received::Answered {
        result_seq: seq,
        outcome: Outcome::Refused,
        reason: Some(reason),
    }
}
