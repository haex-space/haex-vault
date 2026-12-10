use nostr::event::Kind;

use super::{wrap_shaped, WrapShape};
use crate::agent_host::protocol::limits::{MAX_EVENT_BYTES, MAX_SEALED_BYTES};
use crate::sync::keys::DeviceKeys;
use crate::sync::presence::{mailbox_keys, GIFT_WRAP_KIND};

#[test]
fn the_largest_escaped_agent_envelope_fits_the_relay_wrap_limit() {
    let sender = DeviceKeys::generate();
    let (_, recipient) = mailbox_keys(&[3u8; 32], 7).expect("mailbox keys");
    let envelope = serde_json::to_string(&serde_json::json!({
        "text": "\\".repeat(MAX_EVENT_BYTES / 2 - 6),
    }))
    .expect("the envelope serializes");
    assert!(envelope.len() <= MAX_EVENT_BYTES);

    let wrapped = wrap_shaped(
        WrapShape {
            kind: GIFT_WRAP_KIND,
            backdate_secs: 0,
            expires_after_secs: None,
            max_bytes: MAX_SEALED_BYTES,
        },
        Kind::TextNote,
        &sender.device_secret,
        &envelope,
        &recipient,
    )
    .expect("the escaped envelope fits the relay limit");

    assert!(wrapped.as_json().len() <= MAX_SEALED_BYTES);
}
