//! How rows of blocked vaults are parked, stay parked and resume, including after reconnecting.

use super::*;

#[test]
fn a_parked_vault_stays_parked_when_another_vault_later_succeeds() {
    let anna = ChatDevice::genesis(&[]);
    queued(&anna.db, 1_000);
    let message = MESSAGE.parse().expect("uuid");
    anna.db
        .write_blocking(move |tx| {
            ensure_delivery(tx, message, OTHER)?;
            let pending = vec![PEER, OTHER];
            tx.execute(
                "UPDATE chat_outbox_no_sync SET pending = ?1, awaiting = ?2 WHERE id = 'e1'",
                params![
                    serde_json::to_string(&pending).expect("pending"),
                    serde_json::to_string(&pending).expect("awaiting")
                ],
            )?;
            Ok(())
        })
        .expect("second delivery");
    anna.db
        .write_blocking(|tx| Ok(park_vault(tx, PEER, 2_000)?))
        .expect("peer blocked this vault");
    let entry = due(&anna.db, 7_000).remove(0);
    attempt(
        &anna.db,
        &entry,
        Attempt {
            accepted: vec![OTHER.to_owned()],
            ..Attempt::default()
        },
        7_000,
    );
    let other_delivery = ids::delivery_id(MESSAGE.parse().expect("uuid"), OTHER).to_string();
    anna.db
        .write_blocking(move |tx| {
            tx.execute(
                "UPDATE chat_deliveries SET delivered_at = 7001 WHERE id = ?1",
                params![other_delivery],
            )?;
            Ok(())
        })
        .expect("other vault delivered");

    let automatic_resend = 7_000 + resend_after(0);
    assert_eq!(next_at(&anna.db), automatic_resend);
    let entry = due(&anna.db, automatic_resend).remove(0);
    let message = MESSAGE.parse().expect("uuid");
    let sender_vault = anna.me.vault_hex.clone();
    let sender_device = anna.me.device_hex();
    let inserted_by = sender_device.clone();
    anna.db
        .write_blocking(move |tx| {
            insert_message(
                tx,
                &MessageRow {
                    id: message,
                    thread_id: uuid::Uuid::nil(),
                    event_id: "e1",
                    sender_vault: &sender_vault,
                    sender_device: &sender_device,
                    text: "message",
                    sent_at: 1_000,
                    received_at: 1_000,
                    inserted_by: &inserted_by,
                },
            )?;
            Ok(())
        })
        .expect("message still exists");
    let me = anna.me.clone();
    assert!(anna
        .db
        .write_blocking(move |tx| Ok(start_resend(tx, &me, &entry)?))
        .expect("automatic resend")
        .is_none());
    assert_eq!(next_at(&anna.db), i64::MAX, "blocked vault stays parked");
    let blocked_resend = anna
        .db
        .write_blocking(|tx| Ok(resend(tx, MESSAGE, 8_000)))
        .expect("manual resend transaction");
    assert!(matches!(
        blocked_resend,
        Err(crate::error::HaexError::InvalidInput { .. })
    ));
}

#[test]
fn an_attempt_snapshot_cannot_unpark_a_row_after_a_blocked_answer() {
    let anna = ChatDevice::genesis(&[]);
    let entry = queued(&anna.db, 1_000);
    anna.db
        .write_blocking(|tx| Ok(park_vault(tx, PEER, 2_000)?))
        .expect("block while the relay attempt is in flight");

    anna.db
        .write_blocking(move |tx| {
            record(
                tx,
                &entry,
                &Attempt {
                    accepted: vec![PEER.to_owned()],
                    ..Attempt::default()
                },
                3_000,
            )?;
            Ok(())
        })
        .expect("record stale attempt");

    assert_eq!(next_at(&anna.db), i64::MAX, "the row stays parked");
    assert!(due(&anna.db, i64::MAX - 1).is_empty());
    assert_eq!(delivery(&anna.db).2.as_deref(), Some("blocked"));
}

#[test]
fn after_reconnecting_waiting_rows_are_due_at_once_but_parked_ones_stay() {
    let anna = ChatDevice::genesis(&[]);
    let entry = queued(&anna.db, 1_000);
    attempt(&anna.db, &entry, not_yet(), 1_000);
    anna.db
        .write_blocking(|tx| Ok(due_now(tx, 2_000)?))
        .expect("due now");
    let waiting = due(&anna.db, 2_000);
    assert_eq!(
        waiting.len(),
        1,
        "no 5 s wait after the connections came back"
    );

    attempt(
        &anna.db,
        &waiting[0],
        Attempt {
            failed: vec![(PEER.to_owned(), FailReason::NoDevices)],
            ..Attempt::default()
        },
        3_000,
    );
    anna.db
        .write_blocking(|tx| Ok(due_now(tx, 4_000)?))
        .expect("due now");
    assert!(
        due(&anna.db, 4_000).is_empty(),
        "a failed row waits for resend"
    );
}

/// Spec 099 FR-010, FR-008: an answer "blocked" stops sending to the vault and parks a row with
/// nothing else to do; its delivery fails with `blocked`. "accepted" makes that vault pending
/// again and due at once, and the failure goes; a row for the own devices keeps its own time.
#[test]
fn a_blocked_vault_parks_its_rows_and_an_accepted_one_resumes_them_at_once() {
    let anna = ChatDevice::genesis(&[]);
    anna.db
        .write_blocking(|tx| {
            ensure_delivery(tx, MESSAGE.parse().expect("uuid"), PEER)?;
            enqueue(
                tx,
                "e1",
                "t1",
                Some(MESSAGE),
                &Rumor {
                    kind: 24120,
                    content: "{}".into(),
                },
                &[PEER.to_owned(), OTHER.to_owned()],
                &[PEER.to_owned()],
                1_000,
            )?;
            Ok(())
        })
        .expect("enqueue");

    anna.db
        .write_blocking(|tx| Ok(park_vault(tx, PEER, 2_000)?))
        .expect("park");
    let parked = due(&anna.db, 1_000);
    assert_eq!(parked.len(), 1, "the own devices are still to do");
    assert_eq!(parked[0].pending, [OTHER.to_owned()]);
    assert_eq!(parked[0].awaiting, [PEER.to_owned()]);
    let (_, failed_at, reason) = delivery(&anna.db);
    assert_eq!(
        (failed_at, reason.as_deref()),
        (Some(2_000), Some("blocked"))
    );

    attempt(
        &anna.db,
        &parked[0],
        Attempt {
            accepted: vec![OTHER.to_owned()],
            ..Attempt::default()
        },
        3_000,
    );
    anna.db
        .write_blocking(|tx| Ok(park_vault(tx, PEER, 4_000)?))
        .expect("park again");
    assert_eq!(next_at(&anna.db), i64::MAX, "nothing else to do: parked");
    assert!(due(&anna.db, i64::MAX - 1).is_empty());

    let me = anna.me.clone();
    anna.db
        .write_blocking(move |tx| Ok(resume_vault(tx, &me, PEER, 5_000)?))
        .expect("resume");
    let resumed = due(&anna.db, 5_000);
    assert_eq!(resumed.len(), 1);
    assert_eq!(resumed[0].pending, [PEER.to_owned()]);
    assert!(!resumed[0].is_resend(), "first-send path: {resumed:?}");
    let (_, failed_at, reason) = delivery(&anna.db);
    assert_eq!((failed_at, reason), (None, None));
}
