//! The resend waits and how a resend drops wraps, ends rows and handles deleted messages.

use super::*;

#[test]
fn the_resends_wait_one_day_three_days_then_seven() {
    let waits: Vec<i64> = (0..5).map(resend_after).collect();
    let day = 24 * 60 * 60 * 1000;
    assert_eq!(waits, [day, 3 * day, 7 * day, 7 * day, 7 * day]);
}

/// Spec 095 T031: before a resend, a vault whose receipt came through the sync leaves `awaiting`;
/// the rest drop their devices' wraps and are pending again.
#[tokio::test]
async fn a_resend_drops_the_awaiting_devices_wraps_and_ends_once_every_receipt_came() {
    let (anna, ben) = two_vaults(&[]).await;
    let phone = anna.link();
    let message = anna.send(&ben, "Hallo");
    let ben_vault = ben.me.vault_hex.clone();
    let row = |db: &VaultDb| {
        db.read_blocking(|r| Ok(super::super::due(r, i64::MAX - 1)?))
            .expect("due")
            .remove(0)
    };
    let entry = row(&anna.db);
    let wraps: Vec<(String, Event)> = [&ben, &phone]
        .iter()
        .map(|to| {
            let event = crate::chat::peer::wrap::wrap(
                nostr::event::Kind::Custom(24122),
                "{}",
                &anna.me.keys.device_secret,
                &to.me.keys.device_pubkey,
                1_000,
            )
            .expect("wrap");
            (to.me.device_hex(), event)
        })
        .collect();
    let id = entry.id.clone();
    anna.db
        .write_blocking(move |tx| {
            for (device, wrap) in &wraps {
                store_sealed(tx, &id, device, wrap)?;
                mark_sealed_accepted(tx, &id, device, 1_000)?;
            }
            tx.execute(
                "UPDATE chat_outbox_no_sync SET pending = '[]' WHERE id = ?1",
                params![id],
            )?;
            Ok(())
        })
        .expect("accepted");
    let entry = row(&anna.db);
    assert!(entry.is_resend());

    let me = anna.me.clone();
    let started = entry.clone();
    let resent = anna
        .db
        .write_blocking(move |tx| Ok(start_resend(tx, &me, &started)?))
        .expect("resend")
        .expect("still awaited");
    assert_eq!(resent.pending, std::slice::from_ref(&ben_vault));
    assert_eq!(resent.resends, 1);
    let (id, phone_hex, ben_hex) = (entry.id.clone(), phone.me.device_hex(), ben.me.device_hex());
    let kept = anna
        .db
        .read_blocking(move |r| Ok((sealed(r, &id, &phone_hex)?, sealed(r, &id, &ben_hex)?)))
        .expect("sealed");
    assert!(kept.0.is_some(), "the own phone's wrap stays");
    assert!(kept.1.is_none(), "Ben's wrap is made again");
    assert_eq!(row(&anna.db).resends, 1);

    // The receipt came to the phone and through the sync to here.
    let delivery = ids::delivery_id(message, &ben_vault).to_string();
    anna.db
        .write_blocking(move |tx| {
            tx.execute(
                "UPDATE chat_deliveries SET delivered_at = 9 WHERE id = ?1",
                params![delivery],
            )?;
            Ok(())
        })
        .expect("delivered");
    let me = anna.me.clone();
    let ended = anna
        .db
        .write_blocking(move |tx| Ok(start_resend(tx, &me, &entry)?))
        .expect("resend");
    assert_eq!(ended, None);
    assert!(anna
        .db
        .read_blocking(|r| Ok(super::super::due(r, i64::MAX - 1)?))
        .expect("due")
        .is_empty());
}

/// Spec 095 T034 with T031: a message whose conversation was deleted on another own device is not
/// sent again.
#[tokio::test]
async fn a_resend_of_a_deleted_message_ends_the_row() {
    let (anna, ben) = two_vaults(&[]).await;
    anna.send(&ben, "Hallo");
    let id = anna
        .db
        .read_blocking(|r| Ok(super::super::due(r, i64::MAX - 1)?))
        .expect("due")
        .remove(0)
        .id;
    let row_id = id.clone();
    anna.db
        .write_blocking(move |tx| {
            tx.execute(
                "UPDATE chat_outbox_no_sync SET pending = '[]' WHERE id = ?1",
                params![row_id],
            )?;
            tx.execute("DELETE FROM chat_peer_messages", &[])?;
            Ok(())
        })
        .expect("deleted elsewhere");
    let entry = anna
        .db
        .read_blocking(|r| Ok(super::super::due(r, i64::MAX - 1)?))
        .expect("due")
        .remove(0);
    let me = anna.me.clone();
    let ended = anna
        .db
        .write_blocking(move |tx| Ok(start_resend(tx, &me, &entry)?))
        .expect("resend");
    assert_eq!(ended, None);
}
