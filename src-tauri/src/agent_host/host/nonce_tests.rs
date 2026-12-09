//! User story 4, what the host keeps of commands (tasks T048): the nonces and the retained
//! results and log rows stay bounded however long the host runs.

use serde_json::json;

use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::testing::harness::HostHarness;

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
