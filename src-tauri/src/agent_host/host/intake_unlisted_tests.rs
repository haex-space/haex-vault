//! What a sender that is not on the list can cost the host (FR-009, FR-010, T069): one
//! `notAllowed` result and one counted log row per sender, for at most `UNLISTED_SENDERS_MAX`
//! senders; every further one is counted in one shared row.

use super::*;
use crate::agent_host::host::unlisted::{self, UnlistedRow};
use crate::agent_host::protocol::limits::UNLISTED_SENDERS_MAX;

fn outsider(n: u32) -> TestSeal {
    let mut key = [0xEE; 32];
    key[..4].copy_from_slice(&n.to_le_bytes());
    TestSeal::new(PeerKey(key))
}

impl Rig {
    fn send_as(&self, from: &TestSeal, envelope: &Envelope) -> Received {
        self.intake
            .receive(&self.seal_from(from, envelope))
            .expect("receive")
    }

    fn unlisted(&self) -> Vec<UnlistedRow> {
        unlisted::rows(&self.store).expect("rows")
    }

    /// Every sealed message waiting for a recipient other than the controller.
    fn outbox_for_others(&self) -> usize {
        self.store
            .outbox_due(i64::MAX, 100_000)
            .expect("outbox")
            .iter()
            .filter(|row| row.recipient != controller())
            .count()
    }
}

#[test]
fn an_unlisted_sender_gets_one_refusal_then_only_a_count() {
    let rig = rig();
    let them = TestSeal::new(stranger());
    assert_eq!(
        rig.send_as(&them, &rig.envelope(MessageType::Stop, json!({}))),
        refused(Reason::NotAllowed, 1)
    );
    rig.clock.advance(MINUTE_MS);
    assert_eq!(
        rig.send_as(&them, &rig.envelope(MessageType::Start, json!({}))),
        Received::Dropped(Dropped::Unlisted)
    );

    assert_eq!(rig.stop.calls(), 0, "no handler ran");
    assert_eq!(rig.results_for(&stranger()).len(), 1, "one result in all");
    assert!(
        rig.store.command_log().expect("log").is_empty(),
        "no row by row log"
    );
    assert_eq!(
        rig.unlisted(),
        vec![UnlistedRow {
            sender: Some(stranger()),
            first_at: START,
            last_at: START + MINUTE_MS,
            last_type: "start".into(),
            count: 2,
        }]
    );
}

#[test]
fn a_message_that_is_no_command_from_an_unlisted_sender_is_only_counted() {
    let rig = rig();
    let them = TestSeal::new(stranger());
    assert_eq!(
        rig.send_as(&them, &rig.envelope(MessageType::Step, json!({}))),
        Received::Ignored
    );
    assert!(rig.store.command_log().expect("log").is_empty());
    assert_eq!(
        rig.outbox_for_others(),
        0,
        "no result for a message that is no command"
    );
    let rows = rig.unlisted();
    assert_eq!(
        (rows.len(), rows[0].count, rows[0].last_type.as_str()),
        (1, 1, "step")
    );

    // Its first command still gets the one refusal: nothing was sent to it yet.
    assert_eq!(
        rig.send_as(&them, &rig.envelope(MessageType::Stop, json!({}))),
        refused(Reason::NotAllowed, 1)
    );
}

#[test]
fn a_recorded_sender_gets_its_first_result_after_the_row_limit_fills() {
    let rig = rig();
    for n in 0..UNLISTED_SENDERS_MAX as u32 {
        rig.send_as(&outsider(n), &rig.envelope(MessageType::Step, json!({})));
    }
    assert_eq!(
        rig.unlisted()
            .iter()
            .filter(|row| row.sender.is_some())
            .count(),
        UNLISTED_SENDERS_MAX
    );

    assert_eq!(
        rig.send_as(&outsider(0), &rig.envelope(MessageType::Stop, json!({})),),
        refused(Reason::NotAllowed, 1)
    );
    assert_eq!(rig.outbox_for_others(), 1);
}

#[test]
fn a_flood_under_fresh_keys_stays_under_the_bound() {
    let rig = rig();
    let senders = UNLISTED_SENDERS_MAX as u32 + 40;
    for n in 0..senders {
        let them = outsider(n);
        for _ in 0..3 {
            rig.send_as(&them, &rig.envelope(MessageType::Stop, json!({})));
        }
    }

    assert_eq!(
        rig.outbox_for_others(),
        UNLISTED_SENDERS_MAX,
        "one result per recorded sender"
    );
    let rows = rig.unlisted();
    assert_eq!(rows.len(), UNLISTED_SENDERS_MAX + 1);
    let shared: Vec<_> = rows.iter().filter(|row| row.sender.is_none()).collect();
    assert_eq!(shared.len(), 1, "one shared row");
    assert_eq!(shared[0].count, 40 * 3);
    assert!(rows
        .iter()
        .filter(|row| row.sender.is_some())
        .all(|row| row.count == 3));
    assert!(rig.store.command_log().expect("log").is_empty());

    // A sender beyond the bound gets nothing, not even its first refusal.
    assert_eq!(
        rig.send_as(
            &outsider(senders + 1),
            &rig.envelope(MessageType::Stop, json!({}))
        ),
        Received::Dropped(Dropped::Unlisted)
    );
}

#[test]
fn a_sender_on_the_list_is_not_affected_by_a_flood() {
    let rig = rig();
    for n in 0..UNLISTED_SENDERS_MAX as u32 + 5 {
        rig.send_as(&outsider(n), &rig.envelope(MessageType::Stop, json!({})));
    }
    assert_eq!(
        rig.send(&rig.envelope(MessageType::Stop, json!({}))),
        Received::Answered {
            result_seq: 1,
            outcome: Outcome::Accepted,
            reason: None,
        }
    );
    assert_eq!(rig.stop.calls(), 1);
    assert_eq!(rig.last_log(), ("stop".into(), "accepted".into(), None));
}
