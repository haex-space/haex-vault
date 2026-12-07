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

#[test]
fn a_command_is_answered_with_a_result_sealed_to_its_sender() {
    let rig = rig();
    let command = rig.envelope(MessageType::Stop, json!({}));
    assert_eq!(
        rig.send(&command),
        Received::Answered {
            result_seq: 1,
            outcome: Outcome::Accepted,
            reason: None
        }
    );
    let results = rig.results_for(&controller());
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].message_type(), Some(MessageType::Result));
    assert_eq!(
        results[0].session, None,
        "a result is on the control stream"
    );
    assert_eq!(results[0].seq, 1);
    assert_eq!(
        results[0].body,
        json!({"of": command.nonce, "outcome": "accepted"})
    );
    assert_eq!(rig.last_log(), ("stop".into(), "accepted".into(), None));
}

#[test]
fn the_data_of_the_handler_is_the_data_of_the_result() {
    let rig = rig_with(
        Stub::answering(|| Reply::Accepted(Some(json!({"session": SESSION})))),
        HostConfig::new(3).accept_controller(controller()),
    );
    rig.send(&rig.envelope(MessageType::Stop, json!({})));
    assert_eq!(
        rig.results_for(&controller())[0].body["data"],
        json!({"session": SESSION})
    );
}

#[test]
fn a_refusal_of_the_handler_is_the_reason_of_the_result() {
    let rig = rig_with(
        Stub::answering(|| Reply::Refused(Reason::UnknownSession)),
        HostConfig::new(3).accept_controller(controller()),
    );
    assert_eq!(
        rig.send(&rig.envelope(MessageType::Stop, json!({}))),
        refused(Reason::UnknownSession, 1)
    );
    assert_eq!(
        rig.results_for(&controller())[0].body["reason"],
        json!("unknownSession")
    );
    assert_eq!(rig.last_log().1, "refused");
}

#[test]
fn results_are_numbered_in_the_stream_of_each_recipient() {
    let rig = rig_with(
        Stub::answering(|| Reply::Accepted(None)),
        HostConfig::new(3)
            .accept_controller(controller())
            .accept_controller(stranger()),
    );
    let other = TestSeal::new(stranger());
    for _ in 0..2 {
        rig.send(&rig.envelope(MessageType::Stop, json!({})));
    }
    let sealed = rig.seal_from(&other, &rig.envelope(MessageType::Stop, json!({})));
    rig.intake.receive(&sealed).expect("receive");

    let seqs = |key: &PeerKey| {
        rig.results_for(key)
            .iter()
            .map(|e| e.seq)
            .collect::<Vec<_>>()
    };
    assert_eq!(seqs(&controller()), vec![1, 2]);
    assert_eq!(seqs(&stranger()), vec![1]);
}

#[test]
fn a_message_whose_seal_does_not_open_is_dropped_without_a_result() {
    let rig = rig();
    let mut sealed = rig.seal_from(
        &rig.controller_seal,
        &rig.envelope(MessageType::Stop, json!({})),
    );
    let last = sealed.len() - 1;
    sealed[last] ^= 1;
    assert_eq!(
        rig.intake.receive(&sealed).expect("receive"),
        Received::Dropped(Dropped::Seal)
    );
    assert_eq!(rig.stop.calls(), 0);
    assert!(rig
        .store
        .outbox_due(i64::MAX, 10)
        .expect("outbox")
        .is_empty());
}

#[test]
fn an_envelope_that_does_not_parse_or_has_an_unknown_version_is_dropped_without_a_result() {
    let rig = rig();
    let garbage = rig
        .controller_seal
        .seal(&host_key(), b"not json", START)
        .expect("seal");
    assert_eq!(
        rig.intake.receive(&garbage).expect("receive"),
        Received::Dropped(Dropped::Parse(ParseError::NotJson))
    );
    let mut value =
        serde_json::to_value(rig.envelope(MessageType::Stop, json!({}))).expect("value");
    value["v"] = json!(2);
    let future = rig
        .controller_seal
        .seal(&host_key(), value.to_string().as_bytes(), START)
        .expect("seal");
    assert_eq!(
        rig.intake.receive(&future).expect("receive"),
        Received::Dropped(Dropped::Parse(ParseError::UnknownVersion))
    );
    assert!(rig
        .store
        .outbox_due(i64::MAX, 10)
        .expect("outbox")
        .is_empty());
    assert_eq!(rig.stop.calls(), 0);
}

#[test]
fn a_message_of_an_unknown_type_or_an_event_is_logged_and_ignored() {
    let rig = rig();
    let mut unknown = rig.envelope(MessageType::Stop, json!({}));
    unknown.kind = "teleport".into();
    assert_eq!(rig.send(&unknown), Received::Ignored);
    assert_eq!(rig.last_log(), ("teleport".into(), "ignored".into(), None));

    assert_eq!(
        rig.send(&rig.envelope(MessageType::Step, json!({}))),
        Received::Ignored,
        "an event is no command"
    );
    assert!(
        rig.store
            .outbox_due(i64::MAX, 10)
            .expect("outbox")
            .is_empty(),
        "no result"
    );
    // It is not fatal: the next command is answered.
    assert!(matches!(
        rig.send(&rig.envelope(MessageType::Stop, json!({}))),
        Received::Answered { .. }
    ));
}

#[test]
fn a_sender_that_is_not_on_the_list_is_refused_and_logged() {
    let rig = rig();
    let outsider = TestSeal::new(stranger());
    let sealed = rig.seal_from(&outsider, &rig.envelope(MessageType::Stop, json!({})));
    assert_eq!(
        rig.intake.receive(&sealed).expect("receive"),
        refused(Reason::NotAllowed, 1)
    );
    assert_eq!(rig.stop.calls(), 0);
    let row = rig.store.command_log().expect("log").pop().expect("row");
    assert_eq!(
        (row.sender, row.reason.as_deref()),
        (stranger(), Some("notAllowed"))
    );
}

#[test]
fn the_validity_is_checked_in_the_order_skew_expired_too_long() {
    let rig = rig();
    let now = rig.clock.now();
    let envelope = |issued: i64, expires: i64| {
        Envelope::new(
            Some(SESSION),
            1,
            MessageType::Stop,
            issued,
            expires,
            json!({}),
        )
    };
    let ahead = now + DEFAULT_SKEW_TOLERANCE_MS + 1;
    assert_eq!(
        rig.send(&envelope(ahead, ahead + MINUTE_MS)),
        refused(Reason::ClockSkew, 1)
    );
    assert_eq!(
        rig.send(&envelope(now - 2 * DAY_MS, now - DAY_MS)),
        refused(Reason::Expired, 2)
    );
    assert_eq!(
        rig.send(&envelope(now, now + DAY_MS + 1)),
        refused(Reason::ValidityTooLong, 3)
    );
    let start = Envelope::new(
        None,
        1,
        MessageType::Start,
        now,
        now + DEFAULT_START_VALIDITY_MS + 1,
        json!({"project": "git:example.org/a/b", "agent": "claude", "prompt": "go", "worktree": false}),
    );
    assert_eq!(rig.send(&start), refused(Reason::ValidityTooLong, 4));
    assert_eq!(rig.stop.calls(), 0);
}

#[test]
fn a_nonce_that_was_used_is_a_replay_but_another_sender_may_use_it() {
    let rig = rig_with(
        Stub::answering(|| Reply::Accepted(None)),
        HostConfig::new(3)
            .accept_controller(controller())
            .accept_controller(stranger()),
    );
    let command = rig.envelope(MessageType::Stop, json!({}));
    assert!(matches!(
        rig.send(&command),
        Received::Answered {
            outcome: Outcome::Accepted,
            ..
        }
    ));
    assert_eq!(rig.send(&command), refused(Reason::Replay, 2));
    assert_eq!(rig.stop.calls(), 1, "the effect ran once");

    let other = TestSeal::new(stranger());
    let sealed = rig.seal_from(&other, &command);
    assert!(matches!(
        rig.intake.receive(&sealed).expect("receive"),
        Received::Answered {
            outcome: Outcome::Accepted,
            ..
        }
    ));
}

#[test]
fn a_replay_is_refused_also_after_the_host_restarted() {
    let rig = rig();
    let command = rig.envelope(MessageType::Stop, json!({}));
    rig.send(&command);

    let dir_path = rig._dir.path().join("host.db");
    let reopened = Arc::new(Store::open(&dir_path, DEFAULT_SKEW_TOLERANCE_MS).expect("reopen"));
    let mut intake = Intake::new(
        reopened,
        Arc::new(TestSeal::new(host_key())),
        rig.clock.clock(),
        HostConfig::new(3).accept_controller(controller()),
    )
    .expect("intake");
    intake.register(MessageType::Stop, Stub::answering(|| Reply::Accepted(None)));
    let sealed = rig.seal_from(&rig.controller_seal, &command);
    // The first store is still open in `rig`; SQLite serialises the two connections.
    assert_eq!(
        intake.receive(&sealed).expect("receive"),
        refused(Reason::Replay, 2)
    );
}

#[test]
fn a_supported_command_with_a_body_that_does_not_fit_is_malformed() {
    let rig = rig();
    assert_eq!(
        rig.send(&rig.envelope(MessageType::Start, json!({"project": 1}))),
        refused(Reason::Malformed, 1)
    );
    assert_eq!(
        rig.send(&rig.envelope(
            MessageType::Start,
            json!({"project": "p", "agent": "a", "prompt": "x", "worktree": false, "cwd": "/etc"})
        )),
        refused(Reason::StartFieldNotAllowed, 2)
    );
    assert_eq!(rig.stop.calls(), 0);
}

#[test]
fn a_command_without_a_handler_is_malformed() {
    let rig = rig();
    assert_eq!(
        rig.send(&rig.envelope(MessageType::Interrupt, json!({}))),
        refused(Reason::Malformed, 1)
    );
}

#[test]
fn every_parseable_command_leaves_a_log_row_whatever_became_of_it() {
    let rig = rig();
    rig.send(&rig.envelope(MessageType::Stop, json!({})));
    rig.send(&rig.envelope(MessageType::Start, json!({"project": 1})));
    let log = rig.store.command_log().expect("log");
    let rows: Vec<_> = log
        .iter()
        .map(|r| (r.kind.as_str(), r.outcome.as_str()))
        .collect();
    assert_eq!(rows, vec![("stop", "accepted"), ("start", "refused")]);
    assert_eq!(log[1].reason.as_deref(), Some("malformed"));
    assert_eq!(log[0].session_id.as_deref(), Some(SESSION));
}

#[test]
fn the_intake_raises_the_high_water_mark_at_each_command() {
    let rig = rig();
    rig.send(&rig.envelope(MessageType::Stop, json!({})));
    assert_eq!(rig.store.time_high_water_ms().expect("mark"), START);
    rig.clock.advance(5 * MINUTE_MS);
    rig.send(&rig.envelope(MessageType::Stop, json!({})));
    assert_eq!(
        rig.store.time_high_water_ms().expect("mark"),
        START + 5 * MINUTE_MS
    );
}

#[test]
fn a_clock_that_jumped_back_cannot_make_an_expired_message_current() {
    let rig = rig();
    let old = rig.envelope(MessageType::Stop, json!({}));
    // A day passes, the host sees a command, then its clock falls back to the time of `old`.
    rig.clock.advance(DAY_MS + MINUTE_MS);
    rig.send(&rig.envelope(MessageType::Stop, json!({})));
    rig.clock.set(START);

    let late = Envelope::new(
        Some(SESSION),
        2,
        MessageType::Stop,
        old.issued_at,
        old.expires_at,
        json!({}),
    );
    assert_eq!(rig.send(&late), refused(Reason::Expired, 2));
}

#[test]
fn the_nonce_and_the_effect_of_a_command_are_recorded_in_one_transaction() {
    let stub = Arc::new(Stub {
        calls: AtomicUsize::new(0),
        reply: || Reply::Accepted(None),
        fail_first: true,
    });
    let rig = rig_with(stub, HostConfig::new(3).accept_controller(controller()));
    let command = rig.envelope(MessageType::Stop, json!({}));
    let sealed = rig.seal_from(&rig.controller_seal, &command);

    // The handler wrote its effect and then failed: nothing stands, not even the nonce or a result.
    assert!(rig.intake.receive(&sealed).is_err());
    assert_eq!(rig.store.latest_seq(SESSION).expect("latest"), 0);
    assert!(rig.store.command_log().expect("log").is_empty());
    assert!(rig
        .store
        .outbox_due(i64::MAX, 10)
        .expect("outbox")
        .is_empty());

    // So the same command can be received again, and then it runs.
    assert!(matches!(
        rig.intake.receive(&sealed).expect("retry"),
        Received::Answered {
            outcome: Outcome::Accepted,
            ..
        }
    ));
    assert_eq!(rig.store.latest_seq(SESSION).expect("latest"), 1);
}

#[test]
fn a_command_that_parses_to_its_typed_body_reaches_the_handler() {
    struct Check;
    impl Handler for Check {
        fn handle(&self, _tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError> {
            assert!(matches!(call.command, Command::Stop));
            assert_eq!(call.sender, controller());
            assert_eq!(call.session, Some(SESSION));
            assert_eq!(call.now_ms, START);
            Ok(Reply::Accepted(None))
        }
    }
    let mut rig = rig();
    rig.intake.register(MessageType::Stop, Arc::new(Check));
    assert!(matches!(
        rig.send(&rig.envelope(MessageType::Stop, json!({}))),
        Received::Answered {
            outcome: Outcome::Accepted,
            ..
        }
    ));
}
