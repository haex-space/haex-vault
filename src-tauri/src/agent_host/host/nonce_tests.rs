//! User story 4, what the host keeps of commands (tasks T048): the nonces and the retained
//! results and log rows stay bounded however long the host runs.

use serde_json::json;

use crate::agent_host::host::commands::Received;
use crate::agent_host::protocol::envelope::{MessageType, Outcome, Reason};
use crate::agent_host::testing::fake_agent::Script;
use crate::agent_host::testing::harness::{HostHarness, PROJECT};

const DAY_MS: i64 = 24 * 60 * 60 * 1_000;

fn count(host: &HostHarness, table: &str) -> i64 {
    host.store
        .transaction(|tx| {
            let sql = format!("SELECT COUNT(*) FROM {table}");
            Ok(tx.tx.query_row(&sql, [], |row| row.get(0))?)
        })
        .expect("the store")
}

#[tokio::test(start_paused = true)]
async fn polling_for_sixty_days_keeps_the_tables_bounded() {
    let host = HostHarness::new([], 1, 4);
    let session = host.create_session("kept");
    for _day in 0..60 {
        for _ in 0..10 {
            host.send_command(0, MessageType::List, None, json!({ "limit": 5 }));
        }
        // A refused command is kept in the log for the person to see.
        host.send_command(
            0,
            MessageType::History,
            Some("nothing"),
            json!({ "after": 0, "limit": 5 }),
        );
        host.advance(DAY_MS).await;
        host.intake.tick().expect("the tick");
    }

    // Results of the last 30 days, nonces only while a command could still be valid.
    assert!(
        count(&host, "results") <= 31 * 11,
        "{}",
        count(&host, "results")
    );
    assert_eq!(count(&host, "nonces"), 0);
    let log = host.store.command_log().expect("the log");
    let lists = log.iter().filter(|row| row.kind == "list").count();
    assert!(lists <= 31 * 10, "{lists}");
    let refused = log.iter().filter(|row| row.outcome == "refused").count();
    assert_eq!(refused, 60, "refused rows stay");
    // The transcript is not touched.
    assert_eq!(host.store.latest_seq(&session).expect("latest"), 1);
}

#[tokio::test(start_paused = true)]
async fn a_command_refused_for_now_spends_its_nonce_and_its_copy_is_a_replay() {
    let host = HostHarness::new(
        [Script::new().pause("end").finish(), Script::new().finish()],
        1,
        1,
    );
    let first = host.start_by_command(0, "first").await;
    let start = host.command(
        MessageType::Start,
        None,
        json!({ "project": PROJECT, "agent": "fake", "prompt": "second", "worktree": false }),
    );
    let sealed = host.seal_from(0, &start);

    // The limit of parallel sessions is reached: the sender is told to try again later.
    let refused = host.intake.receive(&sealed).expect("the store works");
    assert!(
        matches!(
            refused,
            Received::Answered {
                outcome: Outcome::Refused,
                reason: Some(Reason::LimitReached),
                ..
            }
        ),
        "{refused:?}"
    );

    // The limit frees, and the relay delivers the same sealed message again.
    host.send_command(0, MessageType::Stop, Some(&first), json!({}));
    host.settle().await;
    assert!(matches!(
        host.intake.receive(&sealed).expect("the store works"),
        Received::Answered {
            outcome: Outcome::Refused,
            reason: Some(Reason::Replay),
            ..
        }
    ));
    host.settle().await;
    assert_eq!(host.launcher.specs().len(), 1, "the copy starts nothing");
}
