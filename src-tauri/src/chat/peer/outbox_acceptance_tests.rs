//! How accepted, partially accepted and key-waiting vaults are handled and how an accepted row waits for its receipt.

use super::*;

#[test]
fn a_vault_waiting_for_keys_or_sent_already_does_not_fail() {
    let anna = ChatDevice::genesis(&[]);
    let entry = queued(&anna.db, 1_000);
    attempt(&anna.db, &entry, not_yet(), 1_000 + GIVE_UP_MS);
    assert_eq!(delivery(&anna.db), (None, None, None), "waiting for keys");

    let id = ids::delivery_id(MESSAGE.parse().expect("uuid"), PEER).to_string();
    anna.db
        .write_blocking(move |tx| {
            tx.execute(
                "UPDATE chat_deliveries SET sent_at = 5 WHERE id = ?1",
                params![id],
            )?;
            Ok(())
        })
        .expect("sent");
    let entry = due(&anna.db, i64::MAX - 1).remove(0);
    attempt(&anna.db, &entry, unaccepted(), 2_000 + GIVE_UP_MS);
    assert_eq!(delivery(&anna.db), (Some(5), None, None), "sent before");
}

#[test]
fn partial_acceptance_clears_no_relay_but_keeps_the_vault_pending() {
    let anna = ChatDevice::genesis(&[]);
    let entry = queued(&anna.db, 1_000);
    let failed_at = 1_000 + GIVE_UP_MS;
    attempt(&anna.db, &entry, unaccepted(), failed_at);
    assert_eq!(delivery(&anna.db).2.as_deref(), Some("noRelay"));

    let entry = due(&anna.db, i64::MAX - 1).remove(0);
    let next = failed_at + backoff(entry.attempts);
    attempt(
        &anna.db,
        &entry,
        Attempt {
            partial_accepted: vec![PEER.to_owned()],
            ..Attempt::default()
        },
        next,
    );

    assert_eq!(delivery(&anna.db), (None, None, None));
    assert_eq!(due(&anna.db, i64::MAX - 1)[0].pending, [PEER.to_owned()]);
}

/// Spec 095 T019, T031: a message's row stays after a Nostr-Relay took it until the receipt of
/// every awaited vault came, due again a day later; then it goes with its stored wraps.
#[test]
fn an_accepted_row_waits_for_the_receipt_and_goes_with_its_wraps() {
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
                &[PEER.to_owned()],
                &[PEER.to_owned()],
                1_000,
            )?;
            Ok(())
        })
        .expect("enqueue");
    let entry = due(&anna.db, 1_000).remove(0);
    assert_eq!(entry.awaiting, [PEER.to_owned()]);

    let wrap = {
        let keys = crate::sync::keys::DeviceKeys::generate();
        crate::chat::peer::wrap::wrap(
            nostr::event::Kind::Custom(24122),
            "{}",
            &keys.device_secret,
            &anna.me.keys.device_pubkey,
            1_000,
        )
        .expect("wrap")
    };
    let stored = wrap.clone();
    anna.db
        .write_blocking(move |tx| Ok(store_sealed(tx, "e1", PEER, &stored)?))
        .expect("store");
    let sealed_now = |db: &VaultDb| {
        db.read_blocking(|r| Ok(sealed(r, "e1", PEER)?))
            .expect("sealed")
    };
    assert_eq!(
        sealed_now(&anna.db),
        Some(Sealed {
            wrap: wrap.clone(),
            accepted_at: None
        })
    );
    anna.db
        .write_blocking(|tx| Ok(mark_sealed_accepted(tx, "e1", PEER, 1_500)?))
        .expect("accepted");
    assert_eq!(sealed_now(&anna.db).expect("kept").accepted_at, Some(1_500));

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
    assert!(due(&anna.db, 2_000 + RESEND_AFTER_MS[0] - 1).is_empty());
    anna.db
        .write_blocking(|tx| Ok(due_now(tx, 3_000)?))
        .expect("due now");
    assert!(
        due(&anna.db, 3_000).is_empty(),
        "opening the vault does not send again before the day is over"
    );
    assert!(
        due(&anna.db, 2_000 + RESEND_AFTER_MS[0])[0].is_resend(),
        "sent again after a day"
    );
    let accepted_at: Option<i64> = anna
        .db
        .read_blocking(|r| {
            Ok(r.query_row(
                "SELECT accepted_at FROM chat_outbox_no_sync WHERE id = 'e1'",
                &[],
                |row| row.get(0),
            )?
            .flatten())
        })
        .expect("row");
    assert_eq!(accepted_at, Some(2_000));

    anna.db
        .write_blocking(|tx| Ok(delivered(tx, MESSAGE, PEER)?))
        .expect("receipt");
    let rows: i64 = anna
        .db
        .read_blocking(|r| {
            Ok(r.query_row(
                "SELECT (SELECT COUNT(*) FROM chat_outbox_no_sync) \
                   + (SELECT COUNT(*) FROM chat_outbox_sealed_no_sync)",
                &[],
                |row| row.get(0),
            )?
            .unwrap_or_default())
        })
        .expect("count");
    assert_eq!(rows, 0, "the row and its wraps are gone");
}
