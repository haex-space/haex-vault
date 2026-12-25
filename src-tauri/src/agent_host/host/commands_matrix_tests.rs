//! The refusal matrix (T036): one row per row of the validity table and per refusal reason, each
//! against a fresh host with a running session that has the open request `r1`. A refused row
//! leaves the host as it was and writes a log row with its reason; an accepted row has exactly
//! one effect. The skew tolerance is zero, so the boundaries are those of the table.
//!
//! For `storeUnavailable` the store refuses writes when the command arrives; its refusal is held
//! and appended by the tick once the store writes again (T047, T051).

use serde_json::{json, Value};

use crate::agent_host::host::commands::Received;
use crate::agent_host::protocol::envelope::{Envelope, MessageType};
use crate::agent_host::protocol::limits::{COMMAND_VALIDITY_MS, DEFAULT_START_VALIDITY_MS};
use crate::agent_host::protocol::seal::{PeerKey, Seal};
use crate::agent_host::testing::fake_agent::Script;
use crate::agent_host::testing::harness::{HostHarness, PROJECT};
use crate::agent_host::testing::test_seal::TestSeal;

const S: i64 = 1_000;
const MIN: i64 = 60 * S;
const START: i64 = DEFAULT_START_VALIDITY_MS;
const DAY: i64 = COMMAND_VALIDITY_MS;
const UNKNOWN_SESSION: &str = "33333333-3333-4333-8333-333333333333";

#[derive(Clone, Copy, Debug)]
enum Target {
    Control,
    Live,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Expect {
    /// Accepted; the effect is a new session.
    Starts,
    /// Accepted; the effect is one call to the agent.
    Calls,
    /// Accepted; the effect is the data of the result, nothing else changes.
    Reads,
    Refused(&'static str),
}

#[derive(Clone, Copy, Debug)]
enum Prep {
    None,
    /// The same envelope was sent before by controller number `0`.
    SentBefore(usize),
    /// Controller 2 answered `r1` first.
    AnsweredByOther,
    /// Controller number `0` gave an instruction with basis 0 first.
    InstructedBy(usize),
    /// The limit of parallel sessions is the one session already running.
    AtLimit,
    /// The store refuses writes when the command arrives.
    StoreRefuses,
}

struct Row {
    name: &'static str,
    kind: MessageType,
    target: Target,
    body: Value,
    /// How long before now the command was issued; negative is in the future.
    issued_ago: i64,
    validity: i64,
    prep: Prep,
    expect: Expect,
}

fn row(
    name: &'static str,
    kind: MessageType,
    target: Target,
    body: Value,
    (issued_ago, validity): (i64, i64),
    expect: Expect,
) -> Row {
    Row {
        name,
        kind,
        target,
        body,
        issued_ago,
        validity,
        prep: Prep::None,
        expect,
    }
}

fn start() -> Value {
    json!({ "project": PROJECT, "agent": "fake", "prompt": "p", "worktree": false })
}

fn text() -> Value {
    json!({ "text": "go on", "basis": 0 })
}

// One row per line: the matrix is read as a table.
#[rustfmt::skip]
fn rows() -> Vec<Row> {
    use Expect::{Calls, Reads, Refused, Starts};
    use MessageType::{Answer, History, Instruction, Interrupt, List, ResultHistory, Stop};
    use Target::{Control, Live, Unknown};
    let fresh = (0, MIN);
    let mut rows = vec![
        // The validity table: `start`.
        row("start 9:59 old", MessageType::Start, Control, start(), (START - S, START), Starts),
        row("start 10:01 old", MessageType::Start, Control, start(), (START + S, START), Refused("expired")),
        row("start valid 10:01", MessageType::Start, Control, start(), (0, START + S), Refused("validityTooLong")),
        row("start expired and overlong", MessageType::Start, Control, start(), (START + 2 * S, START + S), Refused("expired")),
        // The 24 h rows.
        row("instruction 23:59:59 old", Instruction, Live, text(), (DAY - S, DAY), Calls),
        row("instruction 24:00:01 old", Instruction, Live, text(), (DAY + S, DAY), Refused("expired")),
        row("instruction valid 24:00:01", Instruction, Live, text(), (0, DAY + S), Refused("validityTooLong")),
        row("answer valid 24:00:01", Answer, Live, json!({ "requestId": "r1", "text": "x" }), (0, DAY + S), Refused("validityTooLong")),
        row("list 23:59:59 old", List, Control, json!({ "limit": 5 }), (DAY - S, DAY), Reads),
        row("list 24:00:01 old", List, Control, json!({ "limit": 5 }), (DAY + S, DAY), Refused("expired")),
        row("history valid 24:00:01", History, Live, json!({ "after": 0, "limit": 5 }), (0, DAY + S), Refused("validityTooLong")),
        row("stop 24:00:01 old", Stop, Live, json!({}), (DAY + S, DAY), Refused("expired")),
        // The clock.
        row("issued now", Instruction, Live, text(), (0, MIN), Calls),
        row("issued 1 ms ahead", Instruction, Live, text(), (-1, MIN), Refused("clockSkew")),
        row("start issued 1 s ahead", MessageType::Start, Control, start(), (-S, START), Refused("clockSkew")),
        // The body.
        row("start with a path", MessageType::Start, Control, json!({ "project": PROJECT, "agent": "fake", "prompt": "p", "worktree": false, "path": "/" }), fresh, Refused("startFieldNotAllowed")),
        row("instruction without text", Instruction, Live, json!({}), fresh, Refused("malformed")),
        row("list limit 0", List, Control, json!({ "limit": 0 }), fresh, Refused("malformed")),
        row("list limit 33", List, Control, json!({ "limit": 33 }), fresh, Refused("malformed")),
        row("list limit 32", List, Control, json!({ "limit": 32 }), fresh, Reads),
        row("resultHistory limit 1", ResultHistory, Control, json!({ "after": 0, "limit": 1 }), fresh, Refused("malformed")),
        row("resultHistory limit 2", ResultHistory, Control, json!({ "after": 0, "limit": 2 }), fresh, Reads),
        row("resultHistory limit 33", ResultHistory, Control, json!({ "after": 0, "limit": 33 }), fresh, Refused("malformed")),
        row("instruction on the control stream", Instruction, Control, text(), fresh, Refused("malformed")),
        // The session and the request.
        row("instruction to an unknown session", Instruction, Unknown, text(), fresh, Refused("unknownSession")),
        row("history of an unknown session", History, Unknown, json!({ "after": 0, "limit": 5 }), fresh, Refused("unknownSession")),
        row("history beyond the latest", History, Live, json!({ "after": 99, "limit": 5 }), fresh, Refused("rangeBeyondLatest")),
        row("history from 0", History, Live, json!({ "after": 0, "limit": 5 }), fresh, Reads),
        row("answer to an unknown request", Answer, Live, json!({ "requestId": "r9", "text": "x" }), fresh, Refused("notOpen")),
        row("answer to the open request", Answer, Live, json!({ "requestId": "r1", "text": "x" }), fresh, Calls),
        row("interrupt", Interrupt, Live, json!({}), fresh, Calls),
        row("stop", Stop, Live, json!({}), fresh, Calls),
        row("start of an unknown project", MessageType::Start, Control, json!({ "project": "git:x/y", "agent": "fake", "prompt": "p", "worktree": false }), fresh, Refused("unknownProject")),
        row("start of an unknown agent", MessageType::Start, Control, json!({ "project": PROJECT, "agent": "other", "prompt": "p", "worktree": false }), fresh, Refused("unknownAgent")),
    ];
    let mut with = |name, kind, target, body, prep, expect| {
        rows.push(Row { name, kind, target, body, issued_ago: 0, validity: MIN, prep, expect });
    };
    with("the same command again", Instruction, Live, text(), Prep::SentBefore(0), Refused("replay"));
    // An instruction would be outdated by the first copy's input: an interrupt has no basis.
    with("the same nonce from another sender", Interrupt, Live, json!({}), Prep::SentBefore(1), Calls);
    with("an answer after another controller's", Answer, Live, json!({ "requestId": "r1", "text": "x" }), Prep::AnsweredByOther, Refused("alreadyAnswered"));
    // Outdated instructions (amendment 2026-12-22).
    with("an instruction after another controller's", Instruction, Live, text(), Prep::InstructedBy(2), Refused("outdated"));
    with("an instruction after the own", Instruction, Live, text(), Prep::InstructedBy(0), Calls);
    with("an interrupt after another controller's instruction", Interrupt, Live, json!({}), Prep::InstructedBy(2), Calls);
    with("an instruction with a basis beyond the latest", Instruction, Live, json!({ "text": "go on", "basis": 99 }), Prep::None, Refused("rangeBeyondLatest"));
    with("an instruction without a basis", Instruction, Live, json!({ "text": "go on" }), Prep::None, Refused("malformed"));
    with("start over the limit", MessageType::Start, Control, start(), Prep::AtLimit, Refused("limitReached"));
    with("start while the store refuses writes", MessageType::Start, Control, start(), Prep::StoreRefuses, Refused("storeUnavailable"));
    rows
}

/// What a command can change on the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Snapshot {
    sessions: usize,
    events: u64,
    calls: usize,
}

fn snapshot(host: &HostHarness) -> Snapshot {
    let sessions = host
        .store
        .transaction(|tx| tx.sessions_after(None, 100))
        .expect("the store");
    let events = sessions
        .iter()
        .map(|s| host.store.latest_seq(&s.id).expect("latest"))
        .sum();
    Snapshot {
        sessions: sessions.len(),
        events,
        calls: host.launcher.agent(0).calls().len(),
    }
}

/// A host with tolerance zero and a running session that has the open request `r1`.
async fn fixture(prep: Prep) -> (HostHarness, String) {
    let max_sessions = if matches!(prep, Prep::AtLimit) { 1 } else { 4 };
    let scripts = [
        Script::new()
            .ask("r1", "Which branch?")
            .pause("end")
            .finish(),
        Script::new().pause("end").finish(),
    ];
    let host = HostHarness::with_tolerance(scripts, 3, max_sessions, 0);
    let (id, _task) = host.start_session("live").await;
    host.settle().await;
    (host, id)
}

async fn run(row: &Row) {
    let (host, live) = fixture(row.prep).await;
    let session = match row.target {
        Target::Control => None,
        Target::Live => Some(live.as_str()),
        Target::Unknown => Some(UNKNOWN_SESSION),
    };
    let now = host.clock.now();
    let issued = now - row.issued_ago;
    let envelope = Envelope::new(
        session,
        1,
        row.kind,
        issued,
        issued + row.validity,
        row.body.clone(),
    );
    match row.prep {
        Prep::SentBefore(from) => {
            // The first time is accepted; a fresh `r1` answer is not needed for an instruction.
            let first = host.send_from(from, &envelope);
            assert!(matches!(first, Received::Answered { .. }), "{}", row.name);
            host.settle().await;
        }
        Prep::AnsweredByOther => {
            host.send_command(
                2,
                MessageType::Answer,
                Some(&live),
                json!({ "requestId": "r1", "text": "first" }),
            );
            host.settle().await;
        }
        Prep::InstructedBy(from) => {
            host.send_command(from, MessageType::Instruction, Some(&live), text());
            assert_eq!(
                host.last_result(from)["outcome"],
                "accepted",
                "{}",
                row.name
            );
            host.settle().await;
        }
        Prep::None | Prep::AtLimit | Prep::StoreRefuses => {}
    }
    let before = snapshot(&host);
    let log_before = host.store.command_log().expect("the log").len();

    let refuses = matches!(row.prep, Prep::StoreRefuses);
    host.store.refuse_writes(refuses);
    let received = host.send_from(0, &envelope);
    host.settle().await;
    if refuses {
        assert_eq!(received, Received::Held, "{}", row.name);
        host.store.refuse_writes(false);
        host.tick().await.expect("the probe commits");
    } else {
        assert!(
            matches!(received, Received::Answered { .. }),
            "{}",
            row.name
        );
    }
    let after = snapshot(&host);
    let result = host.last_result(0);
    let log = host.store.command_log().expect("the log");
    assert_eq!(log.len(), log_before + 1, "{}: one log row", row.name);
    let logged = log.last().expect("a log row");

    match row.expect {
        Expect::Refused(reason) => {
            assert_eq!(result["outcome"], "refused", "{}: {result}", row.name);
            assert_eq!(result["reason"], reason, "{}", row.name);
            assert_eq!(before, after, "{}: no effect", row.name);
            assert_eq!(
                (logged.outcome.as_str(), logged.reason.as_deref()),
                ("refused", Some(reason)),
                "{}",
                row.name
            );
        }
        accepted => {
            assert_eq!(result["outcome"], "accepted", "{}: {result}", row.name);
            assert_ne!(logged.outcome, "refused", "{}", row.name);
            let (sessions, calls) = match accepted {
                Expect::Starts => (1, 0),
                Expect::Calls => (0, 1),
                _ => (0, 0),
            };
            assert_eq!(after.sessions - before.sessions, sessions, "{}", row.name);
            assert_eq!(after.calls - before.calls, calls, "{}", row.name);
            if accepted == Expect::Reads {
                assert_eq!(before, after, "{}: reading changes nothing", row.name);
                assert!(result.get("data").is_some(), "{}: the data", row.name);
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn every_row_of_the_matrix() {
    let rows = rows();
    assert!(rows.len() >= 30, "{} rows", rows.len());
    for row in &rows {
        run(row).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_replay_is_refused_also_after_the_store_was_reopened() {
    let (host, _live) = fixture(Prep::None).await;
    let envelope = host.command(MessageType::List, None, json!({ "limit": 5 }));
    host.send_from(0, &envelope);
    assert_eq!(host.last_result(0)["outcome"], "accepted");

    let reopened = host.reopened_intake();
    let again = reopened
        .receive(&host.seal_from(0, &envelope))
        .expect("the store works");
    assert!(
        matches!(
            again,
            Received::Answered {
                reason: Some(crate::agent_host::protocol::envelope::Reason::Replay),
                ..
            }
        ),
        "{again:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_sender_not_on_the_list_is_refused_and_counted() {
    let (host, _live) = fixture(Prep::None).await;
    let stranger = TestSeal::new(PeerKey([7; 32]));
    let envelope = host.command(MessageType::List, None, json!({ "limit": 5 }));
    let sealed = stranger
        .seal(
            &host.host_key,
            &envelope.to_bytes().expect("bytes"),
            host.clock.now(),
        )
        .expect("sealed");

    let received = host.intake.receive(&sealed).expect("the store works");
    assert!(
        matches!(
            received,
            Received::Answered {
                reason: Some(crate::agent_host::protocol::envelope::Reason::NotAllowed),
                ..
            }
        ),
        "{received:?}"
    );
    assert!(host.store.command_log().expect("the log").is_empty());
    let counted = crate::agent_host::host::unlisted::rows(&host.store)
        .expect("the rows")
        .pop()
        .expect("a row");
    assert_eq!(counted.sender, Some(PeerKey([7; 32])));
    assert_eq!(counted.count, 1);
}

#[tokio::test(start_paused = true)]
async fn a_message_that_does_not_parse_or_has_an_unknown_type_gets_no_result() {
    let (host, live) = fixture(Prep::None).await;
    let results = host.results_for(0).len();

    let garbage = host.seal_bytes_from(0, b"not an envelope");
    assert!(matches!(
        host.intake.receive(&garbage).expect("the store works"),
        Received::Dropped(_)
    ));
    let mut unknown_version = host.command(MessageType::List, None, json!({ "limit": 5 }));
    unknown_version.v = 2;
    assert!(matches!(
        host.send_from(0, &unknown_version),
        Received::Dropped(_)
    ));
    // A type this version does not know is logged and ignored.
    let mut unknown_type = host.command(MessageType::Instruction, Some(&live), text());
    unknown_type.kind = "teleport".to_owned();
    assert_eq!(host.send_from(0, &unknown_type), Received::Ignored);
    assert_eq!(
        host.store
            .command_log()
            .expect("the log")
            .pop()
            .expect("a row")
            .outcome,
        "ignored"
    );

    assert_eq!(
        host.results_for(0).len(),
        results,
        "no result for any of them"
    );
}
