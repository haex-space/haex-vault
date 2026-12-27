//! What receiving a wrap leaves in the relay cursor.

use haex_crdt::rusqlite::params;
use nostr::event::{EventBuilder, FinalizeEvent, Kind};
use nostr::key::Keys;
use nostr::types::Timestamp;

use super::{prepare, receive_one};
use crate::chat::peer::test_support::ChatDevice;
use crate::storage::query::Query;

#[test]
fn a_future_dated_wrap_does_not_move_the_cursor_past_now() {
    let anna = ChatDevice::genesis(&[]);
    let now = anna.clock.now();
    let wrap = EventBuilder::new(Kind::GiftWrap, "x")
        .custom_created_at(Timestamp::from_secs((now / 1000) as u64 + 1_000_000))
        .finalize(&Keys::generate())
        .expect("wrap");
    let relay = "wss://relay.example".to_owned();
    let prepared = prepare(&wrap, Some(relay), &anna.me.keys.device_secret, now, 0);
    let me = anna.me.clone();
    anna.db
        .write_blocking(move |tx| Ok(receive_one(tx, &me, prepared, now).map(drop)?))
        .expect("receive");

    let cursor: Option<i64> = anna
        .db
        .read_blocking(|r| {
            r.query_row(
                "SELECT newest_created_at FROM chat_relay_cursors_no_sync",
                params![],
                |row| row.get(0),
            )
        })
        .expect("cursor");
    assert_eq!(cursor, Some(now / 1000));
}
