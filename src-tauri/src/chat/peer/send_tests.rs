//! Queuing messages and receipts (spec 072 US2, FR-012, FR-022, FR-024).

use super::*;
use crate::chat::peer::test_support::ChatDevice;

const BEN: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

fn direct(anna: &ChatDevice) -> Uuid {
    let own = anna.me.vault_hex.clone();
    anna.db
        .write_blocking(move |tx| Ok(store::open_direct(tx, &own, BEN, 1)?))
        .expect("open")
}

fn send(anna: &ChatDevice, thread: Uuid, event: &str, text: &str) -> Result<Uuid> {
    let (me, event, text) = (anna.me.clone(), event.to_owned(), text.to_owned());
    anna.db
        .write_blocking(move |tx| Ok(message(tx, &me, thread, &event, &text, Vec::new(), 100)?))
}

fn outbox(anna: &ChatDevice) -> Vec<outbox::Entry> {
    anna.db
        .read_blocking(|r| Ok(outbox::due(r, i64::MAX - 1)?))
        .expect("outbox")
}

#[test]
fn a_message_becomes_its_row_a_delivery_and_an_outbox_row_once() {
    let anna = ChatDevice::genesis(&[]);
    let thread = direct(&anna);
    let first = send(&anna, thread, "e1", "  Kommst du?  ").expect("send");
    let retry = send(&anna, thread, "e1", "Kommst du?").expect("retry");
    assert_eq!(first, retry, "the same idempotency key sends once");

    let rows = outbox(&anna);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].message_id.as_deref(),
        Some(first.to_string().as_str())
    );
    assert_eq!(rows[0].pending, [BEN.to_owned(), anna.me.vault_hex.clone()]);
    assert_eq!(
        rows[0].awaiting,
        [BEN.to_owned()],
        "spec 095: until Ben's receipt"
    );
    let rumor: envelope::Envelope = serde_json::from_str(&rows[0].rumor.content).expect("rumor");
    assert_eq!(rumor.to, To::Direct(BEN.into()));
    assert_eq!(rumor.from, anna.me.vault_hex);
    assert!(
        rumor.card.starts_with("haex:card:"),
        "R5: the own card rides along"
    );

    let list = anna
        .db
        .read_blocking({
            let own = anna.me.vault_hex.clone();
            move |r| {
                Ok(crate::chat::peer::messages::list(
                    r,
                    &own,
                    thread,
                    Default::default(),
                )?)
            }
        })
        .expect("list");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].text.as_deref(), Some("Kommst du?"));
    assert!(list[0].own);
    assert_eq!(
        list[0].delivery,
        Some(crate::chat::peer::messages::DeliveryState::Waiting)
    );
}

#[test]
fn an_empty_text_or_an_agent_thread_is_refused() {
    let anna = ChatDevice::genesis(&[]);
    let thread = direct(&anna);
    assert!(send(&anna, thread, "e1", "   ").is_err());
    assert!(send(&anna, Uuid::new_v4(), "e3", "hallo").is_err());
    assert!(outbox(&anna).is_empty());
}

#[test]
fn a_message_has_no_character_limit_but_the_wrap_and_the_bound() {
    let anna = ChatDevice::genesis(&[]);
    let thread = direct(&anna);
    send(&anna, thread, "e1", &"a".repeat(5_000)).expect("5,000 characters fit one wrap");

    let large = send(&anna, thread, "e2", &"a".repeat(15_000)).expect_err("over one wrap");
    assert!(large.to_string().contains("chat.error.tooLarge"), "{large}");
    let long = send(
        &anna,
        thread,
        "e3",
        &"a".repeat(envelope::MAX_TEXT_CHARS + 1),
    )
    .expect_err("over the bound");
    assert!(long.to_string().contains("chat.error.tooLong"), "{long}");
    assert_eq!(outbox(&anna).len(), 1, "only the first one was queued");
}

fn fits_text(anna: &ChatDevice, thread: Uuid, text: &str) -> bool {
    let (me, text) = (anna.me.clone(), text.to_owned());
    anna.db
        .read_blocking(move |r| Ok(fits(r, &me, thread, &text, &[], 100)?))
        .expect("fits")
}

#[test]
fn a_text_fits_inline_by_the_size_of_its_encoded_event_not_by_its_length() {
    let anna = ChatDevice::genesis(&[]);
    let thread = direct(&anna);
    assert!(fits_text(&anna, thread, &"a".repeat(5_000)));
    assert!(!fits_text(&anna, thread, &"a".repeat(15_000)));
    // Escaping doubles every quote in the event and again in the ratchet's plaintext (spec 095),
    // so as many quotes as there were letters do not fit although the letters do.
    assert!(!fits_text(&anna, thread, &"\"".repeat(5_000)));
    // Four bytes each: 3,000 characters are 12,000 bytes.
    assert!(!fits_text(&anna, thread, &"😀".repeat(3_000)));
    assert!(fits_text(&anna, thread, &"😀".repeat(1_000)));
}

#[test]
fn a_note_always_fits_and_a_missing_conversation_is_an_error() {
    let anna = ChatDevice::genesis(&[]);
    let own = anna.me.vault_hex.clone();
    let note = anna
        .db
        .write_blocking(move |tx| Ok(store::open_note(tx, &own, 1)?))
        .expect("note");
    assert!(fits_text(&anna, note, &"a".repeat(200_000)));

    let (me, missing) = (anna.me.clone(), Uuid::new_v4());
    let error = anna
        .db
        .read_blocking(move |r| Ok(fits(r, &me, missing, "hallo", &[], 100)?))
        .expect_err("no such conversation");
    assert!(error.to_string().contains("direct conversation"), "{error}");
}

fn incoming(anna: &ChatDevice, thread: Uuid, event: &str, sort_at: i64) {
    let event = event.to_owned();
    anna.db
        .write_blocking(move |tx| {
            receive::insert_message(
                tx,
                &MessageRow {
                    id: ids::message_id(thread, BEN, &event),
                    thread_id: thread,
                    event_id: &event,
                    sender_vault: BEN,
                    sender_device: "dev",
                    text: "hallo",
                    sent_at: sort_at,
                    received_at: sort_at,
                    inserted_by: "d",
                },
            )?;
            Ok(())
        })
        .expect("incoming");
}

fn read(anna: &ChatDevice, thread: Uuid, upto: i64) -> bool {
    let me = anna.me.clone();
    anna.db
        .write_blocking(move |tx| Ok(read_up_to(tx, &me, thread, upto, 500)?))
        .expect("read")
}

#[test]
fn reading_queues_a_read_receipt_for_the_newly_read_messages_only_with_receipts_on() {
    let anna = ChatDevice::genesis(&[]);
    let thread = direct(&anna);
    incoming(&anna, thread, "e1", 10);
    incoming(&anna, thread, "e2", 20);
    assert!(read(&anna, thread, 10));
    assert!(!read(&anna, thread, 10), "nothing new");
    assert!(read(&anna, thread, 20));
    let receipts: Vec<Receipt> = outbox(&anna)
        .iter()
        .map(|row| serde_json::from_str(&row.rumor.content).expect("receipt"))
        .collect();
    let mut read_sets: Vec<Vec<String>> = receipts.iter().map(|r| r.read.clone()).collect();
    read_sets.sort();
    assert_eq!(read_sets, [vec!["e1".to_owned()], vec!["e2".to_owned()]]);
    assert!(receipts.iter().all(|r| r.thread == To::Direct(BEN.into())));

    incoming(&anna, thread, "e3", 30);
    anna.db
        .write_blocking(|tx| Ok(settings::set_read_receipts(tx, false)?))
        .expect("off");
    assert!(read(&anna, thread, 30));
    assert_eq!(outbox(&anna).len(), 2, "FR-024: off sends none");
}

#[test]
fn a_large_backlog_is_read_in_receipts_that_fit() {
    let anna = ChatDevice::genesis(&[]);
    let thread = direct(&anna);
    let events: Vec<String> = (0..500).map(|i| format!("{i:032x}")).collect();
    for (event, sort_at) in events.iter().zip(10..) {
        incoming(&anna, thread, event, sort_at);
    }
    assert!(read(&anna, thread, 1_000));

    let mut read: Vec<String> = outbox(&anna)
        .iter()
        .flat_map(|row| {
            serde_json::from_str::<Receipt>(&row.rumor.content)
                .expect("receipt")
                .read
        })
        .collect();
    read.sort();
    assert_eq!(read, events);
}
