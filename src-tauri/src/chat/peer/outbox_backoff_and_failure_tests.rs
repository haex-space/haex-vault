//! The back-off waits, failed attempts, the failure after 24 hours and permanent or relay-less failures of the outbox.

use super::*;

#[test]
fn the_waits_grow_to_fifteen_minutes() {
    let waits: Vec<i64> = (1..=7).map(backoff).collect();
    assert_eq!(
        waits,
        [5_000, 15_000, 60_000, 300_000, 900_000, 900_000, 900_000]
    );
}

#[test]
fn a_failed_attempt_waits_and_the_row_survives_a_restart() {
    let anna = ChatDevice::genesis(&[]);
    let entry = queued(&anna.db, 1_000);
    attempt(&anna.db, &entry, not_yet(), 1_000);
    assert!(due(&anna.db, 5_999).is_empty(), "waits 5 s");
    let again = due(&anna.db, 6_000);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].attempts, 1);

    attempt(&anna.db, &again[0], not_yet(), 6_000);
    assert!(due(&anna.db, 20_999).is_empty(), "then 15 s");

    // A new handle on the same vault, as after closing and opening it again.
    let reopened = anna.member.device.vault_db();
    assert_eq!(
        due(&reopened, 21_000).len(),
        1,
        "the outbox is in the vault"
    );
    assert_eq!(
        reopened.read_blocking(|r| Ok(next_due(r)?)).expect("next"),
        Some(21_000)
    );
}

#[test]
fn an_accepted_vault_is_sent_and_the_row_waits_for_its_receipt() {
    let anna = ChatDevice::genesis(&[]);
    let entry = queued(&anna.db, 1_000);
    attempt(
        &anna.db,
        &entry,
        Attempt {
            accepted: vec![PEER.to_owned()],
            ..Attempt::default()
        },
        2_000,
    );
    assert_eq!(delivery(&anna.db).0, Some(2_000));
    let resend = due(&anna.db, 2_000 + resend_after(0)).remove(0);
    assert!(resend.is_resend());
    assert_eq!(resend.awaiting, [PEER]);
}

/// Spec 095 T028: no end, and a clear failure.
#[test]
fn after_24_hours_the_delivery_fails_but_is_still_tried_and_an_accepted_wrap_clears_it() {
    let anna = ChatDevice::genesis(&[]);
    let entry = queued(&anna.db, 1_000);
    attempt(&anna.db, &entry, unaccepted(), 1_000 + GIVE_UP_MS - 1);
    assert_eq!(delivery(&anna.db), (None, None, None), "not before 24 h");

    anna.db
        .write_blocking(|tx| {
            tx.execute(
                "UPDATE chat_outbox_no_sync SET attempts = 40 WHERE id = 'e1'",
                &[],
            )?;
            Ok(())
        })
        .expect("set the persisted retry count");
    let entry = due(&anna.db, i64::MAX - 1).remove(0);
    let later = 1_000 + GIVE_UP_MS;
    attempt(&anna.db, &entry, unaccepted(), later);
    let (sent, failed, reason) = delivery(&anna.db);
    assert_eq!(sent, None);
    assert_eq!(failed, Some(later));
    assert_eq!(reason.as_deref(), Some("noRelay"));
    assert_eq!(
        next_at(&anna.db),
        later + 900_000,
        "still tried, at the last back-off step"
    );

    let entry = due(&anna.db, later + 900_000).remove(0);
    attempt(&anna.db, &entry, unaccepted(), later + 900_000);
    assert_eq!(delivery(&anna.db).1, Some(later), "marked once");

    let entry = due(&anna.db, i64::MAX - 1).remove(0);
    attempt(
        &anna.db,
        &entry,
        Attempt {
            accepted: vec![PEER.to_owned()],
            ..Attempt::default()
        },
        later + 2_000_000,
    );
    assert_eq!(
        delivery(&anna.db),
        (Some(later + 2_000_000), None, None),
        "an accepted wrap clears the failure and sets sent_at"
    );
}

#[test]
fn no_nostr_relay_fails_at_once_but_keeps_trying_and_resend_makes_it_due() {
    let anna = ChatDevice::genesis(&[]);
    let entry = queued(&anna.db, 1_000);
    attempt(
        &anna.db,
        &entry,
        Attempt {
            failed: vec![(PEER.to_owned(), FailReason::NoRelay)],
            ..Attempt::default()
        },
        2_000,
    );
    let (_, failed, reason) = delivery(&anna.db);
    assert_eq!(failed, Some(2_000));
    assert_eq!(reason.as_deref(), Some("noRelay"));
    assert_eq!(next_at(&anna.db), 7_000, "not parked");
    assert_eq!(due(&anna.db, 7_000)[0].pending, [PEER.to_owned()]);

    let found = anna
        .db
        .write_blocking(|tx| Ok(resend(tx, MESSAGE, 3_000)?))
        .expect("resend");
    assert!(found);
    assert_eq!(delivery(&anna.db).1, None, "the failure is cleared");
    let again = due(&anna.db, 3_000);
    assert_eq!(again.len(), 1, "due at once");
    assert_eq!(again[0].attempts, 0);
}

#[test]
fn a_permanent_failure_is_recorded_at_once() {
    let anna = ChatDevice::genesis(&[]);
    let entry = queued(&anna.db, 1_000);
    attempt(
        &anna.db,
        &entry,
        Attempt {
            failed: vec![(PEER.to_owned(), FailReason::NoDevices)],
            ..Attempt::default()
        },
        2_000,
    );
    let (_, failed, reason) = delivery(&anna.db);
    assert_eq!(failed, Some(2_000));
    assert_eq!(reason.as_deref(), Some("noDevices"));
    assert!(
        due(&anna.db, i64::MAX - 1).is_empty(),
        "parked, not retried"
    );
    assert!(
        anna.db
            .write_blocking(|tx| Ok(resend(tx, MESSAGE, 3_000)?))
            .expect("resend"),
        "the parked row is found again"
    );
    assert_eq!(due(&anna.db, 3_000)[0].pending, [PEER.to_owned()]);
    assert!(
        !anna
            .db
            .write_blocking(|tx| Ok(resend(tx, "unknown", 3_000)?))
            .expect("resend"),
        "a message sent from another device has no row here"
    );
}
